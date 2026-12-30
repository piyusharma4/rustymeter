//! Gives the Windows program its icon and version. Other systems need nothing.

fn main() {
    println!("cargo:rerun-if-changed=assets/rustymeter.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon_with_id("assets/rustymeter.ico", "1").set("ProductName", "rustymeter").set("FileDescription", "rustymeter");
        resource.compile().expect("the icon is built in with the Windows SDK or MinGW");
    }
}
