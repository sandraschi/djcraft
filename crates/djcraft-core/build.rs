//! djcraft-core build: embed optional storytold/craft-i18n catalogs.
//! English-only when CRAFT_I18N_DIR is unset (compliant fallback per rule 16).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=CRAFT_I18N_DIR");
    println!("cargo::rerun-if-env-changed=CRAFT_I18N_REQUIRED");
    match craft_i18n_build::Catalogs::new("djcraft")
        .app_dir("locales")
        .write("craft_i18n.rs")
    {
        Ok(locales) => {
            let codes: Vec<&str> = locales.iter().map(|l| l.code.as_str()).collect();
            println!("cargo::warning=craft-i18n embedded locales: {:?}", codes);
        }
        Err(e) => {
            // English-only fallback: table is written empty by the builder.
            println!("cargo::warning=craft-i18n not embedded ({e}); English-only build");
        }
    }
}
