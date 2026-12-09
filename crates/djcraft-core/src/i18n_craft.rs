//! Shared-i18n path (storytold/craft-i18n via craft-libs).
//!
//! Phase 1: English-only until `CRAFT_I18N_DIR` points at a `craft-i18n`
//! checkout pinned by `craft-i18n.rev`. The generated `CRAFT_I18N` table is
//! then empty and every lookup falls back to the English source text
//! (rule 16: missing translation shows in English, never blocks).
//!
//! The legacy hand table in [`crate::i18n`] stays authoritative until the
//! call-site migration lands; this module proves the shared plumbing builds.

include!(concat!(env!("OUT_DIR"), "/craft_i18n.rs"));

/// Locales DJCraft offers. Mirrors [`crate::i18n::AppLocale::all`].
pub const OFFERED: &[&str] = &["en", "de", "fr", "es", "ja", "ko", "zh"];

pub static I18N: std::sync::LazyLock<craft_i18n::I18n> = std::sync::LazyLock::new(|| {
    let (i18n, problems) = craft_i18n::I18n::new(CRAFT_I18N, OFFERED);
    for p in &problems {
        log::warn!("translation catalog: {p}");
    }
    i18n
});

thread_local! {
    static CURRENT: std::cell::Cell<craft_i18n::Lang> =
        const { std::cell::Cell::new(craft_i18n::Lang::EN) };
}

/// Translate English source text into the current language.
pub fn tl(source: &str) -> &str {
    CURRENT.with(|c| I18N.t(c.get(), source))
}

/// Switch the shared current language by code (`"auto"` follows the system).
pub fn set_shared_lang(code: &str) -> bool {
    let lang = if code.eq_ignore_ascii_case("auto") {
        I18N.system_lang()
    } else {
        match I18N.from_code(code) {
            Some(l) => l,
            None => return false,
        }
    };
    CURRENT.with(|c| c.set(lang));
    true
}

/// Current shared language code (e.g. `"de"`).
pub fn shared_lang_code() -> String {
    CURRENT.with(|c| I18N.code(c.get()).to_string())
}

/// All problems across every embedded locale (empty in English-only builds).
pub fn check_all_problems() -> Vec<String> {
    I18N.check_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_table_builds_and_falls_back_to_english() {
        // No CRAFT_I18N_DIR in CI for phase 1: table empty, English out.
        // Only locales with an embedded catalog resolve; the rest wait
        // for the data checkout (German catalog lands with it).
        let _ = &*I18N;
        assert_eq!(tl("Deck A (Left)"), "Deck A (Left)");
        assert!(set_shared_lang("auto"));
        assert!(set_shared_lang("en"));
        assert!(!set_shared_lang("xx-none"));
        let _ = shared_lang_code();
        // Empty table has no problems to report.
        let _ = check_all_problems();
    }
}
