//! KD Music core for Android: the proven Rust logic from the egui build
//! (`src/core.rs` InnerTube client + `src/jam.rs` Listen Together),
//! exposed to the native Jetpack Compose UI via UniFFI.
//! Heavy work (parsing, stream resolution, Jam protocol) stays here;
//! the Kotlin side batches high-level calls and renders the results.

uniffi::setup_scaffolding!();

#[path = "../../src/core.rs"]
pub mod core;
#[path = "../../src/jam.rs"]
pub mod jam;
pub mod ffi;
