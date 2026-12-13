//! Desktop dev entry: runs the same egui app in a phone-sized window.
//! On Android this binary is unused — `android_main` in lib.rs is the entry.

fn main() -> eframe::Result<()> {
    let _ = env_logger::try_init();
    ytmusic::app::run(ytmusic::app::desktop_options())
}
