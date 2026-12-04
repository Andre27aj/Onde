fn main() {
    // Cible réelle (et pas l'hôte) : permet `cargo check --target x86_64-pc-windows-msvc` depuis un Mac.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/platform/mac/tap.m")
            .flag("-fobjc-arc")
            .flag("-Wno-unused-parameter")
            .flag("-mmacosx-version-min=14.2")
            .compile("ondetap");
        println!("cargo:rerun-if-changed=src/platform/mac/tap.m");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
    tauri_build::build()
}
