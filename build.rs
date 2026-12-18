fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "Video Joiner - une videos con fundidos");
        res.set("ProductName", "Video Joiner");
        res.set("LegalCopyright", "");
        res.set_language(0x0c0a); // espanol (Espana)
        if let Err(e) = res.compile() {
            println!("cargo:warning=No se pudo incrustar el icono: {}", e);
        }
    }
}
