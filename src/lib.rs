//! Fully-Rust Android YouTube Music player (sub-project of ytm-rs/KD Music).
//! See ../README.md for what was ported from `upstream/` and what was not.

pub mod app;
pub mod core;
pub mod player;
pub mod streaming;

/// Entry point for android.app.NativeActivity: the framework loads
/// libytmusic.so and calls `android_main` with the AndroidApp handle.
/// No Java/Kotlin classes are involved anywhere in the APK.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn android_main(app: android_activity::AndroidApp) {
    let _ = env_logger::try_init();
    let mut options = eframe::NativeOptions::default();
    options.android_app = Some(app);
    let _ = app::run(options);
}
