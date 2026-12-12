// the build script runs on the machine that builds, so the target is read from cargo at run time
fn main() {
    // only a Windows exe has an icon, other targets skip this
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        // collects the extra data that gets stitched into the exe
        let mut resource = winresource::WindowsResource::new();
        // the icon shown in Explorer and the taskbar
        resource.set_icon("assets/nudge.ico");
        // the name and description are taken from Cargo.toml, so Properties shows them
        resource.compile().unwrap();
    }
}