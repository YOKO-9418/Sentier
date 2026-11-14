//! Compilation de l'interface Slint (style Fluent, clair/sombre).
fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        // Échec de compilation de l'UI : arrêt explicite du build.
        eprintln!("{e}");
        std::process::exit(1);
    }
}
