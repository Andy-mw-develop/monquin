fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("error al compilar la interfaz Slint");

    // Icono y datos de versión del .exe (Propiedades > Detalles en Windows).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Icono propio del negocio (marca/propia/icono.ico, no se sube a git) o el genérico.
        let propio = "../../marca/propia/icono.ico";
        let icono = if std::path::Path::new(propio).is_file() { propio } else { "ui/icono.ico" };
        println!("cargo:rerun-if-changed=ui/icono.ico");
        println!("cargo:rerun-if-changed={propio}");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icono)
            .set("ProductName", "MONQUIN")
            .set("FileDescription", "MONQUIN · Punto de venta e inventario")
            .set("CompanyName", "MONQUIN")
            .set("LegalCopyright", "© MONQUIN")
            .set("OriginalFilename", "monquin.exe");
        res.compile().expect("no se pudo incrustar el icono en el ejecutable");
    }
}
