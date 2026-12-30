fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-changed=src/microphone.m");
    cc::Build::new()
        .file("src/microphone.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("mic");
    for framework in ["Foundation", "AVFoundation", "CoreAudio", "AppKit"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
