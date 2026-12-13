//! Mobile egui UI + backend thread, following upstream's shape
//! (`backend.rs`: UI sends `Req`s, drains `Resp`s each frame) reduced to
//! Home / Search / tap-to-play queue / transport bar. Touch-sized rows.

use std::collections::HashMap;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;

use crate::core::{Client, Track};
use crate::player::PlayerHandle;

pub enum Req {
    Home,
    Search(String),
    Playlist(String),
}

pub enum Resp {
    Tracks(Vec<Track>),
    Cards(Vec<crate::core::Card>),
    /// (list index, mp4 bytes)
    StreamReady(usize, Vec<u8>),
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

/// Second backend path: play requests carry the Track itself (the UI owns
/// the list), so the stream hop stays one round-trip.
pub enum PlayReq { Resolve(Track, usize) }

fn spawn_player_backend(tx: Sender<Resp>, rx: Receiver<PlayReq>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let client = Client::new();
            while let Ok(PlayReq::Resolve(track, idx)) = rx.recv() {
                let id = track.id.clone();
                let resolved = async {
                    let stream = client.aac_stream(&id).await?;
                    client.fetch_stream(&stream).await
                };
                match resolved.await {
                    Ok(bytes) => { let _ = tx.send(Resp::StreamReady(idx, bytes)); }
                    Err(e) => { let _ = tx.send(Resp::Error(format!("Play {id}: {e:#}"))); }
                }
            }
        });
    });
}

pub struct App {
    req_tx: Sender<Req>,
    play_tx: Sender<PlayReq>,
    resp_rx: Receiver<Resp>,
    tracks: Vec<Track>,
    cards: Vec<crate::core::Card>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    query: String,
    status: String,
    current: Option<usize>,
    player: PlayerHandle,
    volume: f32,
    /// Seek slider drag    /// position, if the user is dragging.
    seek_drag: Option<f32>,
    /// Timestamps (s) of the current track when known.
    duration_s: f32,
    was_playing: bool,
}

impl App {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (req_tx, req_rx) = unbounded::<Req>();
        let (play_tx, play_rx) = unbounded::<PlayReq>();
        let (resp_tx, resp_rx) = unbounded::<Resp>();
        spawn_backend(resp_tx.clone(), req_rx);
        spawn_player_backend(resp_tx, play_rx);
        let mut app = Self {
            req_tx, play_tx, resp_rx,
            tracks: Vec::new(), cards: Vec::new(), thumbs: HashMap::new(),
            query: String::new(),
            status: "Loading Home…".into(),
            current: None,
            player: PlayerHandle::new(),
            volume: 0.8,
            seek_drag: None,
            duration_s: 0.0,
            was_playing: false,
        };
        if let Some(f) = &app.player.failed { app.status = f.clone(); }
        let _ = app.req_tx.send(Req::Home);
        app
    }

    fn play_index(&mut self, idx: usize) {
        if let Some(t) = self.tracks.get(idx) {
            self.current = Some(idx);
            self.duration_s = t.duration.map(|d| d as f32).unwrap_or(0.0);
            self.status = format!("Loading {}…", t.title);
            self.was_playing = true;
            let _ = self.play_tx.send(PlayReq::Resolve(t.clone(), idx));
        }
    }

    fn next(&mut self) {
        if let Some(c) = self.current
            && c + 1 < self.tracks.len() { self.play_index(c + 1); }
    }

    fn prev(&mut self) {
        if let Some(c) = self.current.filter(|&c| c > 0) { self.play_index(c - 1); }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(resp) = self.resp_rx.try_recv() {
            match resp {
                Resp::Tracks(t) => {
                    self.status = format!("{} songs", t.len());
                    self.tracks = t;
                }
                Resp::Cards(c) => { self.cards = c; }
                Resp::StreamReady(idx, bytes) => {
                    self.duration_s = self.tracks.get(idx).and_then(|t| t.duration).map(|d| d as f32).unwrap_or(0.0);
                    match self.player.play_bytes(bytes) {
                        Ok(()) => {
                            self.player.set_volume(self.volume);
                            self.status = self.tracks.get(idx).map(|t| t.title.clone()).unwrap_or_default();
                            self.was_playing = true;
                        }
                        Err(e) => self.status = e,
                    }
                }
                Resp::Error(e) => self.status = e,
            }
        }
        // Auto-advance at end of track.
        if self.was_playing && self.current.is_some() && self.player.finished() && !self.player.is_paused() {
            self.was_playing = false;
            self.next();
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    /// Cached artwork by URL; on a miss, spawn the download once and let
    /// `update` upload it when it lands. Takes the URL by value so the
    /// caller isn't holding a borrow of `self.tracks`.
    fn thumb_for(&mut self, url: String) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(&url) {
            return t.clone();
        }
        self.thumbs.insert(url.clone(), None);
        let (tx2, rx2) = unbounded::<Vec<u8>>();
        let fetch_url = url.clone();
        std::thread::spawn(move || {
            if let Ok(r) = reqwest::blocking::Client::new().get(&fetch_url).send()
                && let Ok(b) = r.error_for_status().and_then(|r| r.bytes()) {
                    let _ = tx2.send(b.to_vec());
                }
        });
        PENDING.with(|p| p.borrow_mut().push((url, rx2)));
        None
    }
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<(String, Receiver<Vec<u8>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        // Upload finished thumbnails.
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            let mut done = Vec::new();
            p.retain(|(url, rx)| match rx.try_recv() {
                Ok(bytes) => { done.push((url.clone(), bytes)); false }
                Err(_) => true,
            });
            for (url, bytes) in done {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let img = img.to_rgba8();
                    let (w, h) = (img.width() as usize, img.height() as usize);
                    let tex = ctx.load_texture(url.clone(), egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()), egui::TextureOptions::LINEAR);
                    self.thumbs.insert(url, Some(tex));
                }
            }
        });

        egui::Panel::top("search").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let resp = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search songs…").desired_width(f32::INFINITY));
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let q = self.query.trim().to_owned();
                    if !q.is_empty() {
                        self.status = format!("Searching “{q}”…");
                        let _ = self.req_tx.send(Req::Search(q));
                    }
                }
                if ui.button("Go").clicked() {
                    let q = self.query.trim().to_owned();
                    if !q.is_empty() {
                        self.status = format!("Searching “{q}”…");
                        let _ = self.req_tx.send(Req::Search(q));
                    }
                }
                if ui.button("Home").clicked() {
                    self.status = "Loading Home…".into();
                    let _ = self.req_tx.send(Req::Home);
                }
            });
            ui.add_space(4.0);
        });

        egui::Panel::bottom("player").show(ui, |ui| {
            let (cur_title, cur_artist) = match self.current.and_then(|i| self.tracks.get(i)) {
                Some(t) => (t.title.clone(), t.artist_line()),
                None => ("Nothing playing".into(), String::new()),
            };
            ui.label(egui::RichText::new(cur_title).strong().size(16.0));
            if !cur_artist.is_empty() { ui.label(egui::RichText::new(cur_artist).color(egui::Color32::GRAY)); }
            let pos = self.seek_drag.unwrap_or_else(|| self.player.pos().as_secs_f32());
            let dur = if self.duration_s > 0.0 { self.duration_s } else { pos.max(1.0) };
            let mut seek = pos;
            let r = ui.add(egui::Slider::new(&mut seek, 0.0..=dur).show_value(false));
            if r.drag_started() { self.seek_drag = Some(seek); }
            if r.dragged() { self.seek_drag = Some(seek); }
            if r.drag_stopped() {
                self.player.seek(Duration::from_secs_f32(seek));
                self.seek_drag = None;
            }
            ui.horizontal(|ui| {
                if ui.button("⏮").clicked() { self.prev(); }
                let label = if self.player.is_paused() { "▶" } else { "⏸" };
                if ui.button(label).clicked() { self.player.toggle(); }
                if ui.button("⏭").clicked() { self.next(); }
                ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false).text("Vol"));
                self.player.set_volume(self.volume);
            });
            ui.label(egui::RichText::new(&self.status).color(egui::Color32::GRAY).small());
        });

        egui::CentralPanel::default().show(ui, |ui| {
            // Home cards (playlists/mixes): tap to load that page's songs.
            let mut card_pressed: Option<String> = None;
            if !self.cards.is_empty() {
                let cards = self.cards.clone();
                egui::ScrollArea::horizontal().id_salt("cards").show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for c in &cards {
                            if ui.button(format!("{}\n{}", c.title, c.subtitle)).clicked() {
                                card_pressed = Some(c.browse_id.clone());
                            }
                        }
                    });
                });
                ui.separator();
            }
            let pressed = {
                let mut p = None;
                // Snapshot the rows first: artwork lookup needs &mut self.
                let rows: Vec<(String, String, Option<String>)> = self.tracks.iter()
                    .map(|t| (t.title.clone(), t.artist_line(), t.thumb.clone())).collect();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (i, (title, artist, thumb_url)) in rows.iter().enumerate() {
                        let is_cur = self.current == Some(i);
                        ui.horizontal(|ui| {
                            if let Some(url) = thumb_url.clone() {
                                if let Some(tex) = self.thumb_for(url) {
                                    ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(48.0, 48.0))));
                                } else {
                                    ui.label(egui::RichText::new("🎵").size(28.0));
                                }
                            }
                            let text = format!("{}{}\n{}", if is_cur { "▶ " } else { "" }, title, artist);
                            let btn = egui::Button::new(text).min_size(egui::vec2(ui.available_width(), 56.0));
                            if ui.add(btn).clicked() { p = Some(i); }
                        });
                    }
                    if self.tracks.is_empty() {
                        ui.label("No songs yet — check the connection and tap Home.");
                    }
                });
                p
            };
            if let Some(i) = pressed { self.play_index(i); }
            if let Some(id) = card_pressed {
                self.status = "Loading playlist…".into();
                let _ = self.req_tx.send(Req::Playlist(id));
            }
        });
    }
}

/// Shared entry used by both the desktop `main` and Android `android_main`.
pub fn run(options: eframe::NativeOptions) -> eframe::Result<()> {
    eframe::run_native(
        "KD Music",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

pub fn desktop_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("KD Music (Android shell, desktop dev)")
            .with_inner_size([420.0, 800.0])
            .with_min_inner_size([320.0, 480.0]),
        ..Default::default()
    }
}

