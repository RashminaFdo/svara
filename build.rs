fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/svara.ico");
        res.set_manifest_file("assets/svara.manifest");
        res.set("ProductName", "Svara");
        res.set(
            "FileDescription",
            "Svara — Ultra-lightweight Push-to-Talk Voice-to-Text for Sinhala & English",
        );
        res.set("LegalCopyright", "Copyright (c) 2026 RashminaFdo");
        if let Err(e) = res.compile() {
            eprintln!("Warning: winresource failed: {e}");
        }
    }
}
