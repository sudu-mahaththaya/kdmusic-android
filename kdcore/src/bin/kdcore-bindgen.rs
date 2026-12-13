//! Minimal UniFFI binding generator (library mode):
//!   kdcore-bindgen <libkdcore.so> <out-dir>
//! Generates Kotlin bindings from the proc-macro metadata in the .so.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: kdcore-bindgen <library.so> <out-dir>");
        std::process::exit(2);
    }
    let library = camino::Utf8PathBuf::from(&args[1]);
    let out_dir = camino::Utf8PathBuf::from(&args[2]);
    let generator = uniffi_bindgen::bindings::KotlinBindingGenerator;
    let supplier = uniffi_bindgen::EmptyCrateConfigSupplier;
    let components = uniffi_bindgen::library_mode::generate_bindings(
        &library,
        None,
        &generator,
        &supplier,
        None,
        &out_dir,
        false,
    )
    .expect("generate kotlin bindings");
    println!("bindings written to {} ({} components)", out_dir, components.len());
    for c in &components {
        println!("component: {}", c.ci.crate_name());
    }
}
