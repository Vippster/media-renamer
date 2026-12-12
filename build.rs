// Gives the Windows program Media Renamer 1's icon and its name in Explorer.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico").set("ProductName", "Media Renamer 2.0").set("FileDescription", "Media Renamer 2.0");
        if let Err(e) = res.compile() {
            // The window still gets the icon at run time; only Explorer's file icon is missing.
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
