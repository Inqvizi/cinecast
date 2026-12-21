fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let icon_path = "../../src-tauri/icons/icon.ico";
        if std::path::Path::new(icon_path).is_file() {
            res.set_icon(icon_path);
        }
        res.set("ProductName", "CineCast");
        res.set("FileDescription", "CineCast Native GPUI Watch Party");
        if let Err(err) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon resource: {err}");
        }
    }
}
