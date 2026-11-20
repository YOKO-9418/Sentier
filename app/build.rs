//! Compilation de l'interface Slint (style Fluent, clair/sombre) et, V5 F,
//! ressource d'icône Windows de l'exe (générée en Rust standard, sans crate).

#[path = "build_res.rs"]
mod build_res;

/// Échec explicite du build (lints `deny` : pas de `panic!`).
fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(1);
}

fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    if let Err(e) = slint_build::compile_with_config("ui/app.slint", config) {
        // Échec de compilation de l'UI : arrêt explicite du build.
        fail(&e.to_string());
    }
    icon_resource();
}

/// V5 F : `assets/sentier.ico` → `OUT_DIR/sentier.res`, passé au lieur pour le
/// binaire seulement (cible Windows MSVC). Icône absente ou invalide : le
/// build ÉCHOUE (jamais d'exe silencieusement sans icône).
fn icon_resource() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_res.rs");
    println!("cargo:rerun-if-changed=assets/sentier.ico");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return;
    }
    let ico = std::fs::read("assets/sentier.ico")
        .unwrap_or_else(|e| fail(&format!("icône de l'exe introuvable (app/assets/sentier.ico) : {e}")));
    let res =
        build_res::res_from_ico(&ico).unwrap_or_else(|e| fail(&format!("app/assets/sentier.ico : {e}")));
    let out = std::env::var_os("OUT_DIR").unwrap_or_else(|| fail("OUT_DIR absent"));
    let path = std::path::Path::new(&out).join("sentier.res");
    if let Err(e) = std::fs::write(&path, res) {
        fail(&format!("écriture de {} impossible : {e}", path.display()));
    }
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
