fn main() {
    println!("cargo:rerun-if-changed=assets/polyview.ico");
    // Puts the icon inside the .exe, so Explorer and the taskbar show it.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/polyview.ico");
        resource.set("ProductName", "Polyview");
        resource.set("FileDescription", "Polyview 3D model viewer");
        resource.compile().expect("could not add the icon to the .exe");
    }
}
