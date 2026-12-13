//! Fully-Rust Android YouTube Music player (sub-project of ytm-rs/KD Music).
//! See ../README.md for what was ported from `upstream/` and what was not.

pub mod app;
pub mod core;
pub mod jam;
pub mod player;
pub mod streaming;

/// Entry point for android.app.NativeActivity: the framework loads
/// libytmusic.so and calls `android_main` with the AndroidApp handle.
/// All app logic is Rust; the only Java in the APK is two tiny
/// build-generated framework-glue classes (media service + provider
/// bootstrapper, see build-apk.sh) that talk to this code via files.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn android_main(app: android_activity::AndroidApp) {
    let _ = env_logger::try_init();
    let mut options = eframe::NativeOptions::default();
    options.android_app = Some(app);
    let _ = app::run(options);
}
