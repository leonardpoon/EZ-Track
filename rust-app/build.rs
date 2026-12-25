//! Gives the Windows program its icon and version details.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("ProductName", "EZ-Track");
        resource.set("FileDescription", "EZ-Track");
        resource.compile().expect("could not add the icon");
    }
}
