//! Audio output: a rodio `Player` on cpal's device sink (AAudio/Oboe on
//! Android, ALSA/PipeWire on desktop dev runs). Bytes are downloaded whole by
//! the backend (MVP) and handed to rodio's Symphonia decoder; upstream streams
//! progressively with seek/trims/bit-exact formats (upstream/src/stream.rs).

use std::io::Cursor;
use std::time::Duration;

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source as _};

pub struct PlayerHandle {
    // Kept alive: the device stream lives here. None when no device exists
    // (headless dev) — the detached Player then just queues silently.
    _sink: Option<MixerDeviceSink>,
    player: Player,
    speed: f32,
    pub failed: Option<String>,
}

impl PlayerHandle {
    pub fn new() -> Self {
        match DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => {
                let player = Player::connect_new(sink.mixer());
                Self { _sink: Some(sink), player, speed: 1.0, failed: None }
            }
            Err(e) => Self {
                _sink: None,
                player: Player::new().0,
                speed: 1.0,
                failed: Some(format!("no audio device: {e}")),
            },
        }
    }

    pub fn play_decoder<R>(&mut self, dec: rodio::Decoder<R>) -> Result<(), String>
    where R: std::io::Read + std::io::Seek + Send + Sync + 'static {
        self.player.stop();
        self.player.append(dec);
        self.player.set_speed(self.speed);
        self.player.play();
        Ok(())
    }

    /// Play a downloaded file; returns its duration.
    pub fn play_file(&mut self, path: &std::path::Path) -> Result<Duration, String> {
        let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let dec = Decoder::new(f).map_err(|e| format!("decoder: {e}"))?;
        let dur = dec.total_duration().unwrap_or_default();
        self.player.stop();
        self.player.append(dec);
        self.player.set_speed(self.speed);
        self.player.play();
        Ok(dur)
    }

    pub fn set_speed(&mut self, v: f32) {
        self.speed = v;
        self.player.set_speed(v);
    }

    pub fn play_bytes(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        self.player.stop();
        match Decoder::new(Cursor::new(bytes)) {
            Ok(src) => {
                self.player.append(src);
                self.player.play();
                Ok(())
            }
            Err(e) => Err(format!("decoder: {e}")),
        }
    }

    pub fn pause(&self) { self.player.pause(); }
    pub fn toggle(&self) {
        if self.player.is_paused() { self.player.play(); } else { self.player.pause(); }
    }
    pub fn is_paused(&self) -> bool { self.player.is_paused() }
    pub fn stop(&self) { self.player.stop(); }
    pub fn set_volume(&self, v: f32) { self.player.set_volume(v.clamp(0.0, 1.0)); }
    pub fn seek(&self, pos: Duration) { let _ = self.player.try_seek(pos); }
    pub fn pos(&self) -> Duration { self.player.get_pos() }
    /// Nothing queued/playing (used to auto-advance the queue).
    pub fn finished(&self) -> bool { self.player.empty() }
    pub fn has_device(&self) -> bool { self._sink.is_some() }
}

impl Default for PlayerHandle {
    fn default() -> Self {
        Self::new()
    }
}
