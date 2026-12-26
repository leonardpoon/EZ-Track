//! Gives the Windows program its icon and version details, and builds in the
//! database login when `EZTRACK_BUNDLE_ENV` names a `.env` file.

fn main() {
    println!("cargo:rerun-if-env-changed=EZTRACK_BUNDLE_ENV");
    let login = match std::env::var("EZTRACK_BUNDLE_ENV") {
        Ok(path) => {
            println!("cargo:rerun-if-changed={path}");
            std::fs::read_to_string(&path).expect("could not read EZTRACK_BUNDLE_ENV")
        }
        Err(_) => String::new(),
    };
    let folder = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(format!("{folder}/bundled.env"), login).expect("could not write bundled.env");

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
