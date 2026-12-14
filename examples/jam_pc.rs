//! PC Jam peer for testing the phone app's Jam flows without the desktop
//! app (phone-as-guest needs a host; phone-as-host needs a guest).
//!
//!   cargo run --example jam_pc -- host [CODE] [NAME] [search query...]
//!   cargo run --example jam_pc -- guest CODE [NAME]
//!
//! Host: seeds its queue from a search, broadcasts state + ticks, applies
//! guest requests. Stdin lines are room chat; commands:
//!   /queen <name>  /unqueen <name>  /toggle  /skip  /seek <ms>  /add <query>
//! Guest: prints every event it receives. Stdin lines are room chat;
//! commands: /add <query>  /next <query>  /toggle  /skip  /prev
//!   /seek <ms>  /jump <index>
//!
//! All peer logging goes to stdout with a flush per line, so it can be
//! tailed from a log file while driving the phone over adb.
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ytmusic::core::{Client, Track};
use ytmusic::jam::{new_code, Cmd, Event, GuestCap, Jam, Member, RoomState, Tick};

fn log(msg: &str) {
    println!("{msg}");
    let _ = std::io::stdout().flush();
}

fn stdin_thread() -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    rx
}

fn search_first(rt: &tokio::runtime::Runtime, query: &str) -> Option<Track> {
    let client = Client::new();
    let hits = rt.block_on(client.search_songs(query)).ok()?;
    hits.into_iter().next()
}

fn search_many(rt: &tokio::runtime::Runtime, query: &str, n: usize) -> Vec<Track> {
    let client = Client::new();
    rt.block_on(client.search_songs(query))
        .map(|h| h.into_iter().take(n).collect())
        .unwrap_or_default()
}

// ------------------------------------------------------------ host

struct HostPlay {
    queue: Vec<Track>,
    index: usize,
    playing: bool,
    base_pos: u64,
    base_at: Instant,
    by: HashMap<String, String>,
    owner: HashMap<String, String>,
    cap: GuestCap,
}

impl HostPlay {
    fn pos_now(&self) -> u64 {
        let pos = self.base_pos;
        if self.playing {
            pos + self.base_at.elapsed().as_millis() as u64
        } else {
            pos
        }
    }
    fn rebase(&mut self, pos: u64) {
        self.base_pos = pos;
        self.base_at = Instant::now();
    }
    fn state(&self) -> RoomState {
        RoomState {
            queue: self.queue.clone(),
            index: self.index,
            by: self.by.clone(),
            owner: self.owner.clone(),
            entries: Vec::new(),
            vid: self.queue.get(self.index).map(|t| t.id.clone()).unwrap_or_default(),
            pos: self.pos_now(),
            playing: self.playing,
            guest_waiting: self.cap,
        }
    }
    fn title_at(&self, i: usize) -> String {
        self.queue
            .get(i)
            .map(|t| format!("{} — {}", t.title, t.artist_line()))
            .unwrap_or_else(|| "?".to_string())
    }
}

fn run_host(code: String, name: String, query: String) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let jam = Jam::start(code.clone(), true, name.clone());
    // Let guests control playback + add songs (the relay enforces this).
    jam.set_control(true, true);

    let seed = search_many(&rt, &query, 3);
    log(&format!(
        "[host] room {code} as {name}; seed query {query:?} -> {} track(s)",
        seed.len()
    ));
    for (i, t) in seed.iter().enumerate() {
        log(&format!("  [{i}] {} — {}", t.title, t.artist_line()));
    }
    let mut play = HostPlay {
        queue: seed,
        index: 0,
        playing: true,
        base_pos: 0,
        base_at: Instant::now(),
        by: HashMap::new(),
        owner: HashMap::new(),
        cap: GuestCap::default(),
    };
    if play.queue.is_empty() {
        play.playing = false;
        log("[host] empty queue (search failed?) — use /add <query> on stdin");
    }

    let lines = stdin_thread();
    let mut members: Vec<Member> = Vec::new();
    let mut welcomed = false;
    let mut last_tick = Instant::now() - Duration::from_secs(10);

    loop {
        while let Some(ev) = jam.try_recv() {
            match ev {
                Event::Welcome { you, members: m, .. } => {
                    welcomed = true;
                    members = m;
                    log(&format!("[host] welcomed as {you}; members: {:?}", names(&members)));
                    jam.send_state(&play.state());
                }
                Event::Members { members: m, .. } => {
                    members = m;
                    log(&format!("[host] members: {:?}", names(&members)));
                    jam.send_state(&play.state());
                }
                Event::Req { from, name: gname, cmd } => {
                    apply_host_cmd(&jam, &mut play, &from, &gname, cmd);
                }
                Event::Chat(c) => log(&format!("[chat] {}: {}", c.name, c.text)),
                Event::Notice(n) => log(&format!("[notice] {n}")),
                Event::Closed(why) => {
                    log(&format!("[closed] {why}"));
                    return;
                }
                Event::Reconnecting => log("[reconnecting]"),
                other => log(&format!("[event] {other:?}")),
            }
        }
        while let Ok(line) = lines.try_recv() {
            let line = line.trim().to_string();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("/queen ") {
                crown(&jam, &members, rest.trim(), true);
            } else if let Some(rest) = line.strip_prefix("/unqueen ") {
                crown(&jam, &members, rest.trim(), false);
            } else if let Some(rest) = line.strip_prefix("/add ") {
                match search_first(&rt, rest.trim()) {
                    Some(t) => {
                        log(&format!("[host] /add -> {} — {}", t.title, t.artist_line()));
                        play.by.insert(t.id.clone(), name.clone());
                        play.owner.insert(t.id.clone(), "host".to_string());
                        play.queue.push(t);
                        if play.queue.len() == 1 {
                            play.playing = true;
                            play.rebase(0);
                        }
                        jam.send_state(&play.state());
                    }
                    None => log("[host] /add: no results"),
                }
            } else if line == "/toggle" {
                play.playing = !play.playing;
                play.rebase(play.pos_now());
                log(&format!("[host] toggle -> playing={}", play.playing));
                jam.send_state(&play.state());
            } else if line == "/skip" {
                if play.index + 1 < play.queue.len() {
                    play.index += 1;
                }
                play.rebase(0);
                log(&format!("[host] skip -> [{}] {}", play.index, play.title_at(play.index)));
                jam.send_state(&play.state());
            } else if let Some(rest) = line.strip_prefix("/seek ") {
                if let Ok(ms) = rest.trim().parse::<u64>() {
                    play.rebase(ms);
                    log(&format!("[host] seek -> {ms}ms"));
                    jam.send_state(&play.state());
                }
            } else if jam.send_chat(&line) {
                log("[host] chat sent");
            }
        }
        if welcomed && last_tick.elapsed() >= Duration::from_secs(3) {
            last_tick = Instant::now();
            jam.send_tick(&Tick {
                vid: play.state().vid,
                pos: play.pos_now(),
                playing: play.playing,
            });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn names(members: &[Member]) -> Vec<String> {
    members.iter().map(|m| m.name.clone()).collect()
}

fn crown(jam: &Jam, members: &[Member], who: &str, queen: bool) {
    match members.iter().find(|m| m.name == who || m.id == who) {
        Some(m) => {
            jam.set_role(&m.id, if queen { Some("queen") } else { None });
            log(&format!("[host] {} -> {}", m.name, if queen { "QUEEN" } else { "uncrowned" }));
        }
        None => log(&format!("[host] no member matching {who:?}")),
    }
}

fn apply_host_cmd(jam: &Jam, play: &mut HostPlay, from: &str, gname: &str, cmd: Cmd) {
    match cmd {
        Cmd::Add { track } => {
            if let Some(cap) = play.cap.limit() {
                let mine = play.owner.values().filter(|o| *o == from).count() as u32;
                if mine >= cap {
                    log(&format!("[host] DENY add from {gname} (cap {cap} reached)"));
                    return;
                }
            }
            log(&format!("[host] guest ADD from {gname}: {} — {}", track.title, track.artist_line()));
            play.by.insert(track.id.clone(), gname.to_string());
            play.owner.insert(track.id.clone(), from.to_string());
            let was_empty = play.queue.is_empty();
            play.queue.push(track);
            if was_empty {
                play.index = 0;
                play.playing = true;
                play.rebase(0);
            }
        }
        Cmd::Next { track } => {
            log(&format!("[host] guest NEXT from {gname}: {} — {}", track.title, track.artist_line()));
            play.by.insert(track.id.clone(), gname.to_string());
            play.owner.insert(track.id.clone(), from.to_string());
            let at = if play.queue.is_empty() { 0 } else { play.index + 1 };
            play.queue.insert(at, track);
            if play.queue.len() == 1 {
                play.playing = true;
                play.rebase(0);
            }
        }
        Cmd::Toggle => {
            play.playing = !play.playing;
            play.rebase(play.pos_now());
            log(&format!("[host] guest TOGGLE from {gname} -> playing={}", play.playing));
        }
        Cmd::Skip => {
            if play.index + 1 < play.queue.len() {
                play.index += 1;
            }
            play.rebase(0);
            log(&format!("[host] guest SKIP from {gname} -> [{}] {}", play.index, play.title_at(play.index)));
        }
        Cmd::Prev => {
            play.index = play.index.saturating_sub(1);
            play.rebase(0);
            log(&format!("[host] guest PREV from {gname} -> [{}] {}", play.index, play.title_at(play.index)));
        }
        Cmd::Seek { pos } => {
            play.rebase(pos);
            log(&format!("[host] guest SEEK from {gname} -> {pos}ms"));
        }
        Cmd::Jump { index } => {
            if index < play.queue.len() {
                play.index = index;
                play.rebase(0);
                log(&format!("[host] guest JUMP from {gname} -> [{}] {}", play.index, play.title_at(play.index)));
            }
        }
    }
    jam.send_state(&play.state());
}

// ------------------------------------------------------------ guest

fn run_guest(code: String, name: String) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let jam = Jam::start(code.clone(), false, name.clone());
    log(&format!("[guest] joining {code} as {name}"));
    let lines = stdin_thread();

    loop {
        while let Some(ev) = jam.try_recv() {
            match ev {
                Event::Welcome { you, host, control, queue, members, roles, chat } => {
                    log(&format!(
                        "[guest] welcomed you={you} host={host} control={control} queue={queue} members={:?} roles={roles:?}",
                        names(&members)
                    ));
                    for c in &chat {
                        log(&format!("[chat-history] {}: {}", c.name, c.text));
                    }
                }
                Event::State(state, _at) => {
                    let queue_titles: Vec<String> = state
                        .queue
                        .iter()
                        .map(|t| format!("{} — {}", t.title, t.artist_line()))
                        .collect();
                    log(&format!(
                        "[guest] STATE index={} playing={} pos={}ms vid={} queue={} by={:?} cap={:?}",
                        state.index,
                        state.playing,
                        state.pos,
                        state.vid,
                        queue_titles.len(),
                        state.by,
                        state.guest_waiting.limit(),
                    ));
                    for (i, t) in queue_titles.iter().enumerate() {
                        let mark = if i == state.index { ">" } else { " " };
                        log(&format!("  {mark} [{i}] {t}"));
                    }
                }
                Event::Tick(tick, _) => {
                    log(&format!("[guest] TICK vid={} playing={} pos={}ms", tick.vid, tick.playing, tick.pos));
                }
                Event::Roles { roles } => log(&format!("[guest] ROLES {roles:?}")),
                Event::Members { host, members } => {
                    log(&format!("[guest] members host={host} {:?}", names(&members)));
                }
                Event::Chat(c) => log(&format!("[chat] {}: {}", c.name, c.text)),
                Event::Notice(n) => log(&format!("[notice] {n}")),
                Event::Closed(why) => {
                    log(&format!("[closed] {why}"));
                    return;
                }
                Event::Reconnecting => log("[reconnecting]"),
                Event::Control { on, queue } => log(&format!("[guest] CONTROL on={on} queue={queue}")),
                Event::Req { .. } => log("[guest] unexpected Req event"),
            }
        }
        while let Ok(line) = lines.try_recv() {
            let line = line.trim().to_string();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("/add ") {
                match search_first(&rt, rest.trim()) {
                    Some(t) => {
                        log(&format!("[guest] /add -> {} — {}", t.title, t.artist_line()));
                        jam.request(Cmd::Add { track: t });
                    }
                    None => log("[guest] /add: no results"),
                }
            } else if let Some(rest) = line.strip_prefix("/next ") {
                match search_first(&rt, rest.trim()) {
                    Some(t) => {
                        log(&format!("[guest] /next -> {} — {}", t.title, t.artist_line()));
                        jam.request(Cmd::Next { track: t });
                    }
                    None => log("[guest] /next: no results"),
                }
            } else if line == "/toggle" {
                jam.request(Cmd::Toggle);
                log("[guest] sent Toggle");
            } else if line == "/skip" {
                jam.request(Cmd::Skip);
                log("[guest] sent Skip");
            } else if line == "/prev" {
                jam.request(Cmd::Prev);
                log("[guest] sent Prev");
            } else if let Some(rest) = line.strip_prefix("/seek ") {
                if let Ok(ms) = rest.trim().parse::<u64>() {
                    jam.request(Cmd::Seek { pos: ms });
                    log(&format!("[guest] sent Seek {ms}"));
                }
            } else if let Some(rest) = line.strip_prefix("/jump ") {
                if let Ok(i) = rest.trim().parse::<usize>() {
                    jam.request(Cmd::Jump { index: i });
                    log(&format!("[guest] sent Jump {i}"));
                }
            } else if jam.send_chat(&line) {
                log("[guest] chat sent");
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("host") => {
            let code = args.get(1).cloned().unwrap_or_else(new_code);
            let name = args.get(2).cloned().unwrap_or_else(|| "PC Host".to_string());
            let query = if args.len() > 3 {
                args[3..].join(" ")
            } else {
                "daft punk one more time".to_string()
            };
            run_host(code, name, query);
        }
        Some("guest") => {
            let code = args.get(1).cloned().unwrap_or_default();
            let name = args.get(2).cloned().unwrap_or_else(|| "PC Guest".to_string());
            if code.is_empty() {
                eprintln!("usage: jam_pc guest CODE [NAME]");
                std::process::exit(2);
            }
            run_guest(code, name);
        }
        _ => {
            eprintln!("usage:\n  jam_pc host [CODE] [NAME] [search query...]\n  jam_pc guest CODE [NAME]");
            std::process::exit(2);
        }
    }
}
