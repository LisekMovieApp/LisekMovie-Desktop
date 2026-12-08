//! Windows: puts the app icon and version details into lisekmovie.exe, so
//! Explorer, desktop shortcuts and taskbar pins show the fox instead of the
//! generic program icon. Other systems take the icon from their packages.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/icons/app/lisekmovie.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("../../assets/icons/app/lisekmovie.ico")
        .set("ProductName", "LisekMovie")
        .set("FileDescription", "LisekMovie")
        .set("CompanyName", "LisekMovie");
    if let Err(error) = resource.compile() {
        // A missing resource compiler must not stop a build: the app works
        // without an embedded icon.
        println!("cargo:warning=no icon in lisekmovie.exe: {error}");
    }
}
