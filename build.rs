//! Build script: embeds the application icon, version information and the
//! application manifest (Per-Monitor-V2 DPI awareness, Common Controls v6,
//! supported OS list) into the executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/clearmind.rc");
    println!("cargo:rerun-if-changed=assets/clearmind.exe.manifest");
    println!("cargo:rerun-if-changed=assets/branding/clearmind.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/clearmind.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("ClearMind-Ressourcen konnten nicht eingebettet werden");
    }
}
