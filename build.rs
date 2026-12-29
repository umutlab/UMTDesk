fn main() {
    println!("cargo:rerun-if-changed=assets");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // Resolve statically linked imports from System32 only, never from the exe's folder.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    // Windows N has no Media Foundation; `media::MEDIA_FOUNDATION` checks before the first call.
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:mfplat.dll");
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:mfreadwrite.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon_with_id("assets/icon.ico", "1");
    resource.set_manifest_file("assets/app.manifest");
    resource.compile().expect("could not embed icon and manifest");
}
