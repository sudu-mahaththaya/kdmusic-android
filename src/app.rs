//! KD Music mobile UI — design inspired by Morphe (morpheapp) and
//! Now in Android: dark teal-accented Material-style surfaces, bottom
//! navigation bar, mini-player, dedicated Now Playing screen, card-based
//! home, chip search, and friendly loading/empty/error states. All in egui
//! (no Compose/CE here — ideas, not code, were taken). Backend-thread shape
//! follows upstream ytm-rs (`backend.rs` Req/Resp channels).

use std::collections::HashMap;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;

use crate::core::{Card, Client, Track};
use crate::player::PlayerHandle;

// ------------------------------------------------------------- design tokens
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x1E, 0xE5, 0xAA); // Morphe teal
const ACCENT_DARK: egui::Color32 = egui::Color32::from_rgb(0x0B, 0x3D, 0x32);
const CARD_FILL: egui::Color32 = egui::Color32::from_rgb(0x17, 0x1D, 0x24);
const SUBTEXT: egui::Color32 = egui::Color32::from_rgb(0x9A, 0xA7, 0xB4);
/// Android NativeActivity lays out edge-to-edge (under status bar/camera
/// punch-hole and the gesture pill); desktop dev keeps a small inset.
const TOP_PAD: f32 = if cfg!(target_os = "android") { 52.0 } else { 10.0 };
const BOTTOM_PAD: f32 = if cfg!(target_os = "android") { 18.0 } else { 4.0 };

#[derive(Clone, PartialEq)]
pub enum Req {
    Home,
    Search(String),
    Playlist(String),
}

pub enum Resp {
    Tracks(Vec<Track>),
    Cards(Vec<Card>),
    StreamReady(usize, rodio::Decoder<crate::streaming::RangedSource>),
    /// (queue index, fraction 0..1; >1.0 = indeterminate)
    Progress(usize, f32),
    Error(String),
}

fn spawn_backend(tx: Sender<Resp>, rx: Receiver<Req>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let client = Client::new();
            while let Ok(req) = rx.recv() {
                match req {
                    Req::Home => match client.home().await {
                        Ok((t, cards)) => {
                            let _ = tx.send(Resp::Cards(cards));
                            let _ = tx.send(Resp::Tracks(t));
                        }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Home: {e:#}"))); }
                    },
                    Req::Playlist(id) => match client.playlist_tracks(&id).await {
                        Ok(t) => { let _ = tx.send(Resp::Tracks(t)); }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Playlist: {e:#}"))); }
                    },
                    Req::Search(q) => match client.search_songs(&q).await {
                        Ok(t) => { let _ = tx.send(Resp::Tracks(t)); }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Search: {e:#}"))); }
                    },
                }
            }
        });
    });
}

pub enum PlayReq { Resolve(Track, usize) }

fn spawn_player_backend(tx: Sender<Resp>, rx: Receiver<PlayReq>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let client = Client::new();
            while let Ok(PlayReq::Resolve(track, idx)) = rx.recv() {
                let id = track.id.clone();
                let stream = match client.aac_stream(&id).await {
                    Ok(s) => s,
                    Err(e) => { let _ = tx.send(Resp::Error(format!("Play: {e:#}"))); continue; }
                };
                // Build the decoder (probes header + moov via range fetches)
                // off-loop; first sound follows within a couple of ranges.
                let built = tokio::task::spawn_blocking(move || {
                    crate::streaming::build_decoder(stream.url, stream.size)
                }).await;
                match built {
                    Ok(Ok(dec)) => { let _ = tx.send(Resp::StreamReady(idx, dec)); }
                    Ok(Err(e)) => { let _ = tx.send(Resp::Error(format!("Play: {e}"))); }
                    Err(e) => { let _ = tx.send(Resp::Error(format!("Play task: {e}"))); }
                }
            }
        });
    });
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<(String, Receiver<Vec<u8>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Home, Search, Player }

pub struct App {
    req_tx: Sender<Req>,
    play_tx: Sender<PlayReq>,
    resp_rx: Receiver<Resp>,
    tracks: Vec<Track>,
    cards: Vec<Card>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    query: String,
    tab: Tab,
    loading: bool,
    buffering: Option<(usize, f32)>,
    error: Option<String>,
    last_req: Option<Req>,
    // Playback snapshot (independent of the browse list — fixes queue bugs
    // when searching/loading while something plays).
    queue: Vec<Track>,
    qpos: Option<usize>,
    now: Option<Track>,
    stream_dur: Option<Duration>,
    pending_pause: bool,
    player: PlayerHandle,
    volume: f32,
    seek_drag: Option<f32>,
    was_playing: bool,
}

fn fmt_dur(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60) }
    else { format!("{}:{:02}", s / 60, s % 60) }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(0x0B, 0x0F, 0x14);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(0x0B, 0x0F, 0x14);
        visuals.selection.bg_fill = ACCENT_DARK;
        visuals.hyperlink_color = ACCENT;
        cc.egui_ctx.set_visuals(visuals);

        let (req_tx, req_rx) = unbounded::<Req>();
        let (play_tx, play_rx) = unbounded::<PlayReq>();
        let (resp_tx, resp_rx) = unbounded::<Resp>();
        spawn_backend(resp_tx.clone(), req_rx);
        spawn_player_backend(resp_tx, play_rx);
        let player = PlayerHandle::new();
        let mut app = Self {
            req_tx, play_tx, resp_rx,
            tracks: Vec::new(), cards: Vec::new(), thumbs: HashMap::new(),
            query: String::new(), tab: Tab::Home,
            loading: true, buffering: None, error: None, last_req: Some(Req::Home),
            queue: Vec::new(), qpos: None, now: None, stream_dur: None, pending_pause: false,
            player, volume: 0.8, seek_drag: None, was_playing: false,
        };
        if let Some(f) = &app.player.failed { app.error = Some(f.clone()); }
        let _ = app.req_tx.send(Req::Home);
        app
    }

    fn send_req(&mut self, req: Req) {
        self.loading = true;
        self.error = None;
        self.last_req = Some(req.clone());
        let _ = self.req_tx.send(req);
    }

    fn send_search(&mut self, q: String) {
        let q = q.trim().to_owned();
        if q.is_empty() { return; }
        self.tab = Tab::Search;
        self.query = q.clone();
        self.send_req(Req::Search(q));
    }

    /// Tap a row in the browse list: snapshot it as the queue and play.
    fn play_from_list(&mut self, idx: usize) {
        if let Some(t) = self.tracks.get(idx).cloned() {
            self.queue = self.tracks.clone();
            self.play_queue(idx, t);
        }
    }

    fn play_queue(&mut self, idx: usize, track: Track) {
        self.stream_dur = None;
        self.pending_pause = false;
        self.qpos = Some(idx);
        self.now = Some(track.clone());
        self.buffering = Some((idx, 2.0));
        self.was_playing = true;
        self.error = None;
        let _ = self.play_tx.send(PlayReq::Resolve(track, idx));
    }

    /// Play/pause tap: while buffering, arm a pause that applies the
    /// moment the stream starts (otherwise the tap was silently lost).
    fn toggle_pause(&mut self) {
        if self.buffering.is_some() {
            self.pending_pause = !self.pending_pause;
        } else {
            self.player.toggle();
        }
    }

    fn play_icon(&self) -> &'static str {
        if self.pending_pause || (self.buffering.is_none() && self.player.is_paused()) { "▶" } else { "⏸" }
    }

    fn next(&mut self) {
        if let (Some(p), Some(t)) = (self.qpos, self.queue.get(self.qpos.unwrap_or(0) + 1).cloned()) {
            let _ = p;
            self.play_queue(p + 1, t);
        }
    }

    fn prev(&mut self) {
        if let Some(p) = self.qpos.filter(|&p| p > 0) {
            if let Some(t) = self.queue.get(p - 1).cloned() { self.play_queue(p - 1, t); }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(resp) = self.resp_rx.try_recv() {
            match resp {
                Resp::Tracks(t) => { self.tracks = t; self.loading = false; }
                Resp::Cards(c) => { self.cards = c; }
                Resp::Progress(idx, frac) => { self.buffering = Some((idx, frac)); }
                Resp::StreamReady(idx, dec) => {
                    if self.qpos == Some(idx) {
                        self.buffering = None;
                        self.stream_dur = {
                            use rodio::Source as _;
                            dec.total_duration()
                        };
                        match self.player.play_decoder(dec) {
                            Ok(()) => {
                                self.player.set_volume(self.volume);
                                if self.pending_pause { self.player.pause(); self.pending_pause = false; }
                                self.was_playing = true;
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Resp::Error(e) => { self.error = Some(e); self.loading = false; self.buffering = None; }
            }
        }
        if self.was_playing && self.buffering.is_none() && self.now.is_some()
            && self.player.finished() && !self.player.is_paused()
        {
            self.was_playing = false;
            self.next();
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    /// Cached artwork by URL; downloads once on a side thread.
    fn thumb_for(&mut self, url: String) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(&url) { return t.clone(); }
        self.thumbs.insert(url.clone(), None);
        let (tx2, rx2) = unbounded::<Vec<u8>>();
        let fetch_url = url.clone();
        std::thread::spawn(move || {
            if let Ok(r) = reqwest::blocking::Client::new().get(&fetch_url).send() {
                if let Ok(b) = r.error_for_status().and_then(|r| r.bytes().map_err(Into::into)) {
                    let _ = tx2.send(b.to_vec());
                }
            }
        });
        PENDING.with(|p| p.borrow_mut().push((url, rx2)));
        None
    }

    fn upload_thumbs(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|(url, rx)| match rx.try_recv() {
                Ok(bytes) => { done.push((url.clone(), bytes)); false }
                Err(_) => true,
            });
        });
        for (url, bytes) in done {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let img = img.to_rgba8();
                let (w, h) = (img.width() as usize, img.height() as usize);
                let tex = ctx.load_texture(url.clone(), egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()), egui::TextureOptions::LINEAR);
                self.thumbs.insert(url, Some(tex));
            }
        }
    }

    fn is_buffering_row(&self, track: &Track) -> Option<f32> {
        match (&self.buffering, &self.now) {
            (Some((_, frac)), Some(now)) if now.id == track.id => Some(*frac),
            _ => None,
        }
    }
    fn is_current(&self, track: &Track) -> bool {
        self.now.as_ref().is_some_and(|n| n.id == track.id)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        self.upload_thumbs(&ctx);

        // ---- bottom: mini-player (when playing) + navigation bar
        egui::Panel::bottom("bottombar").frame(egui::Frame::new().fill(egui::Color32::from_rgb(0x12, 0x18, 0x20))).show(ui, |ui| {
            if self.tab != Tab::Player {
            if let Some(now) = self.now.clone() {
                let dur = self.stream_dur.map(|d| d.as_secs_f32())
                    .or_else(|| now.duration.map(|d| d as f32)).unwrap_or(0.0);
                let pos = self.seek_drag.unwrap_or_else(|| self.player.pos().as_secs_f32());
                if dur > 0.0 {
                    ui.add(egui::ProgressBar::new((pos / dur).clamp(0.0, 1.0)).desired_height(3.0).fill(ACCENT));
                }
                ui.horizontal(|ui| {
                    let tex = now.thumb.clone().and_then(|u| self.thumb_for(u));
                    match tex {
                        Some(tex) => { ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(44.0, 44.0))).corner_radius(6.0)); }
                        None => { ui.add_sized([44.0, 44.0], egui::Label::new(egui::RichText::new("♪").size(20.0).color(SUBTEXT))); }
                    }
                    let mut open = false;
                    ui.vertical(|ui| {
                        let t = ui.add(egui::Label::new(egui::RichText::new(&now.title).size(14.0)).sense(egui::Sense::click()).truncate());
                        let a = ui.add(egui::Label::new(egui::RichText::new(now.artist_line()).size(12.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                        open = t.clicked() || a.clicked();
                    });
                    if open { self.tab = Tab::Player; }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = self.play_icon();
                        if ui.add(egui::Button::new(egui::RichText::new(lbl).size(20.0)).min_size(egui::vec2(44.0, 44.0))).clicked() {
                            self.toggle_pause();
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("⏭").size(18.0)).min_size(egui::vec2(44.0, 44.0))).clicked() {
                            self.next();
                        }
                        if self.buffering.is_some() {
                            ui.spinner();
                        }
                    });
                });
            }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let w = ui.available_width() / 3.0;
                for (tab, icon, label) in [(Tab::Home, "⌂", "Home"), (Tab::Search, "\u{1F50D}", "Search"), (Tab::Player, "♪", "Player")] {
                    let selected = self.tab == tab;
                    let fill = if selected { ACCENT_DARK } else { egui::Color32::TRANSPARENT };
                    let txt = egui::RichText::new(format!("{icon}\n{label}")).size(12.0)
                        .color(if selected { ACCENT } else { SUBTEXT });
                    if ui.add(egui::Button::new(txt).fill(fill).min_size(egui::vec2(w, 52.0))).clicked() {
                        self.tab = tab;
                    }
                }
            });
            ui.add_space(BOTTOM_PAD);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(TOP_PAD);
            // Error banner with retry (Morphe-style friendly recovery).
            if let Some(err) = self.error.clone() {
                let mut retry = false;
                let mut dismiss = false;
                egui::Frame::new().fill(egui::Color32::from_rgb(0x3D, 0x1A, 0x1A)).corner_radius(12.0).inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(format!("⚠ {err}")).color(egui::Color32::from_rgb(0xFF, 0xB0, 0x9E)));
                            if ui.button("Retry").clicked() { retry = true; }
                            if ui.button("Dismiss").clicked() { dismiss = true; }
                        });
                    });
                ui.add_space(6.0);
                if dismiss { self.error = None; }
                if retry {
                    self.error = None;
                    if let Some(req) = self.last_req.clone() { self.send_req(req); }
                }
            }
            match self.tab {
                Tab::Home => self.home_screen(ui),
                Tab::Search => self.search_screen(ui),
                Tab::Player => self.player_screen(ui),
            }
        });
    }
}

impl App {
    fn greeting(&self) -> &'static str {
        use chrono::Timelike;
        match chrono::Local::now().hour() {
            4..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        }
    }

    fn home_screen(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.label(egui::RichText::new(self.greeting()).size(26.0).strong());
        ui.label(egui::RichText::new("Made for you · KD Music").color(SUBTEXT).size(14.0));
        ui.add_space(12.0);

        if self.loading && self.cards.is_empty() {
            ui.horizontal(|ui| { ui.spinner(); ui.label("Loading your mix…"); });
            ui.add_space(10.0);
        }

        let mut open_card: Option<String> = None;
        if !self.cards.is_empty() {
            ui.label(egui::RichText::new("Jump back in").size(18.0).strong());
            ui.add_space(6.0);
            let cards = self.cards.clone();
            egui::ScrollArea::horizontal().id_salt("homecards").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for c in &cards {
                        let mut clicked = false;
                        egui::Frame::new().fill(CARD_FILL).corner_radius(16.0).inner_margin(8.0).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(150.0);
                                if let Some(url) = c.thumb.clone() {
                                    if let Some(tex) = self.thumb_for(url) {
                                        let img = egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(134.0, 134.0)))
                                            .corner_radius(10.0).sense(egui::Sense::click());
                                        if ui.add(img).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { clicked = true; }
                                    } else {
                                        ui.add_sized([134.0, 134.0], egui::Label::new(egui::RichText::new("♪").size(40.0).color(SUBTEXT)));
                                    }
                                } else {
                                    ui.add_sized([134.0, 134.0], egui::Label::new(egui::RichText::new("♪").size(40.0).color(SUBTEXT)));
                                }
                                ui.add_space(6.0);
                                let t = ui.add(egui::Label::new(egui::RichText::new(&c.title).size(14.0).strong()).sense(egui::Sense::click()).truncate());
                                if t.clicked() { clicked = true; }
                                let st = ui.add(egui::Label::new(egui::RichText::new(&c.subtitle).size(12.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                                if st.clicked() { clicked = true; }
                            });
                        });
                        if clicked { open_card = Some(c.browse_id.clone()); }
                    }
                });
            });
            ui.add_space(12.0);
        }

        if self.tracks.is_empty() && !self.cards.is_empty() && !self.loading {
            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("👆 Tap a card above to see its songs").size(15.0).color(SUBTEXT));
            });
        } else if self.tracks.is_empty() && self.cards.is_empty() && !self.loading {
            empty_state(ui, "🎵", "Tap a card above to start listening", "Playlists and mixes from your home feed appear here.");
        } else if !self.tracks.is_empty() {
            ui.label(egui::RichText::new("Quick picks").size(18.0).strong());
            ui.add_space(6.0);
            if let Some(i) = self.track_list(ui, &self.tracks.clone()) { self.play_from_list(i); }
        }
        if let Some(id) = open_card {
            self.queue.clear(); self.qpos = None;
            self.send_req(Req::Playlist(id));
        }
    }

    fn search_screen(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Search").size(26.0).strong());
        ui.add_space(8.0);
        let mut go = false;
        ui.horizontal(|ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut self.query)
                .hint_text("Songs, artists…").font(egui::FontId::proportional(17.0))
                .desired_width(ui.available_width() - 92.0));
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { go = true; }
            if ui.add(egui::Button::new(egui::RichText::new("Search").strong().color(egui::Color32::BLACK))
                .fill(ACCENT).min_size(egui::vec2(80.0, 44.0))).clicked() { go = true; }
        });
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            for q in ["Top hits", "Lo-fi beats", "Workout energy", "Chill vibes", "Party hits", "Oldies gold", "New releases"] {
                if ui.add(egui::Button::new(q).fill(CARD_FILL).min_size(egui::vec2(0.0, 36.0))).clicked() {
                    self.query = q.to_owned();
                    go = true;
                }
            }
        });
        ui.add_space(10.0);
        if go {
            let q = self.query.clone();
            self.send_search(q);
        }
        if self.loading {
            ui.horizontal(|ui| { ui.spinner(); ui.label("Searching…"); });
        } else if self.tracks.is_empty() {
            empty_state(ui, "\u{1F50D}", "Find your next favourite", "Try a song, artist or mood above.");
        } else {
            ui.label(egui::RichText::new(format!("Songs · {}", self.tracks.len())).size(16.0).strong().color(SUBTEXT));
            ui.add_space(4.0);
            if let Some(i) = self.track_list(ui, &self.tracks.clone()) { self.play_from_list(i); }
        }
    }

    fn player_screen(&mut self, ui: &mut egui::Ui) {
        let Some(now) = self.now.clone() else {
            ui.add_space(40.0);
            empty_state(ui, "♪", "Nothing playing yet", "Pick a song from Home or Search and it will show up here.");
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("Go to Home").fill(ACCENT).min_size(egui::vec2(120.0, 44.0))).clicked() { self.tab = Tab::Home; }
                if ui.add(egui::Button::new("Search").min_size(egui::vec2(120.0, 44.0))).clicked() { self.tab = Tab::Search; }
            });
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                let size = ui.available_width().min(320.0);
                let tex = now.thumb.clone().and_then(|u| self.thumb_for(u));
                match tex {
                    Some(tex) => {
                        ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(size, size))).corner_radius(20.0));
                    }
                    None => {
                        egui::Frame::new().fill(CARD_FILL).corner_radius(20.0).show(ui, |ui| {
                            ui.add_sized([size, size], egui::Label::new(egui::RichText::new("♪").size(90.0).color(SUBTEXT)));
                        });
                    }
                }
            });
            ui.add_space(16.0);
            ui.label(egui::RichText::new(&now.title).size(24.0).strong());
            ui.label(egui::RichText::new(now.artist_line()).size(16.0).color(SUBTEXT));
            ui.add_space(10.0);

            // Buffering state replaces the seek bar until audio starts.
            if let Some((_, frac)) = self.buffering {
                if frac > 1.0 {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Buffering…"); });
                } else {
                    ui.label(format!("Buffering… {:.0}%", frac * 100.0));
                    ui.add(egui::ProgressBar::new(frac).desired_height(8.0).fill(ACCENT).animate(true));
                }
            } else {
                let dur = self.stream_dur.map(|d| d.as_secs_f32())
                    .or_else(|| now.duration.map(|d| d as f32)).unwrap_or(0.0);
                let pos = self.seek_drag.unwrap_or_else(|| self.player.pos().as_secs_f32());
                let mut seek = pos;
                ui.horizontal(|ui| {
                    ui.label(fmt_dur(pos));
                    let r = ui.add(egui::Slider::new(&mut seek, 0.0..=dur.max(1.0)).show_value(false));
                    if r.drag_started() || r.dragged() { self.seek_drag = Some(seek); }
                    if r.drag_stopped() {
                        self.player.seek(Duration::from_secs_f32(seek));
                        self.seek_drag = None;
                    }
                    ui.label(fmt_dur(dur));
                });
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let total = 64.0 + 76.0 + 64.0 + 16.0;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                if ui.add(egui::Button::new(egui::RichText::new("⏮").size(26.0)).min_size(egui::vec2(64.0, 64.0))).clicked() { self.prev(); }
                let lbl = self.play_icon();
                if ui.add(egui::Button::new(egui::RichText::new(lbl).size(30.0).color(egui::Color32::BLACK))
                    .fill(ACCENT).min_size(egui::vec2(76.0, 76.0))).clicked() { self.toggle_pause(); }
                if ui.add(egui::Button::new(egui::RichText::new("⏭").size(26.0)).min_size(egui::vec2(64.0, 64.0))).clicked() { self.next(); }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("🔊");
                ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false));
                self.player.set_volume(self.volume);
            });

            // Up next queue.
            if let Some(p) = self.qpos {
                let upcoming: Vec<Track> = self.queue.iter().skip(p + 1).cloned().collect();
                if !upcoming.is_empty() {
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("Up next").size(18.0).strong());
                    ui.add_space(6.0);
                    let mut tapped: Option<usize> = None;
                    for (off, t) in upcoming.iter().enumerate() {
                        if self.track_row(ui, t) { tapped = Some(p + 1 + off); }
                    }
                    if let Some(idx) = tapped {
                        if let Some(t) = self.queue.get(idx).cloned() { self.play_queue(idx, t); }
                    }
                }
            }
        });
    }

    /// One song row: artwork, title/artist, duration or live state. Returns tap.
    fn track_row(&mut self, ui: &mut egui::Ui, track: &Track) -> bool {
        let current = self.is_current(track);
        let buffering = self.is_buffering_row(track);
        let mut tapped = false;
        let frame = if current {
            egui::Frame::new().fill(ACCENT_DARK).corner_radius(14.0).inner_margin(8.0)
        } else {
            egui::Frame::new().fill(egui::Color32::TRANSPARENT).corner_radius(14.0).inner_margin(8.0)
        };
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                // Fixed 52px artwork slot (texture or placeholder) so text never shifts.
                let tex = track.thumb.clone().and_then(|u| self.thumb_for(u));
                let img_resp = match tex {
                    Some(tex) => Some(ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(52.0, 52.0))).corner_radius(8.0))),
                    None => Some(ui.add_sized([52.0, 52.0], egui::Label::new(egui::RichText::new("♪").size(22.0).color(SUBTEXT)))),
                };
                if img_resp.is_some_and(|r| r.clicked()) { tapped = true; }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    let t = ui.add(egui::Label::new(egui::RichText::new(&track.title).size(15.0)).sense(egui::Sense::click()).truncate());
                    let a = ui.add(egui::Label::new(egui::RichText::new(track.artist_line()).size(13.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                    if t.clicked() || a.clicked() { tapped = true; }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(frac) = buffering {
                        if frac > 1.0 { ui.spinner(); }
                        else { ui.label(format!("{:.0}%", frac * 100.0)); ui.spinner(); }
                    } else if current && !self.player.is_paused() {
                        eq_bars(ui);
                    } else if let Some(d) = track.duration {
                        ui.label(egui::RichText::new(fmt_dur(d as f32)).color(SUBTEXT));
                    }
                });
            });
        });
        tapped
    }

    fn track_list(&mut self, ui: &mut egui::Ui, tracks: &[Track]) -> Option<usize> {
        let mut tapped = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, t) in tracks.iter().enumerate() {
                if self.track_row(ui, t) { tapped = Some(i); }
            }
        });
        tapped
    }
}

fn empty_state(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(egui::RichText::new(icon).size(48.0).color(SUBTEXT));
        ui.add_space(8.0);
        ui.label(egui::RichText::new(title).size(18.0).strong());
        ui.label(egui::RichText::new(sub).size(14.0).color(SUBTEXT));
    });
}

/// Tiny animated equalizer for the playing row (Morphe/YT-Music style).
fn eq_bars(ui: &mut egui::Ui) {
    let t = ui.ctx().input(|i| i.time) as f32;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 20.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    for k in 0..3 {
        let h = 6.0 + 10.0 * (0.5 + 0.5 * (t * 6.0 + k as f32 * 1.3).sin());
        let x = rect.min.x + 2.0 + k as f32 * 7.0;
        painter.rect_filled(egui::Rect::from_min_max(
            egui::pos2(x, rect.max.y - h), egui::pos2(x + 4.0, rect.max.y)), 2, ACCENT);
    }
    let _ = resp;
}

/// Shared entry used by both the desktop `main` and Android `android_main`.
pub fn run(options: eframe::NativeOptions) -> eframe::Result<()> {
    eframe::run_native("KD Music", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

pub fn desktop_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("KD Music (Android shell, desktop dev)")
            .with_inner_size([420.0, 860.0])
            .with_min_inner_size([320.0, 480.0]),
        ..Default::default()
    }
}
