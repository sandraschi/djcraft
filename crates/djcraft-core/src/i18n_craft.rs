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

/// Translate English source text into the language named by `code`
/// (`"de"`, `"pt-br"`, …). Unknown codes and missing rows fall back to the
/// English source text, so this never fails. Prefer this at render sites that
/// already hold an explicit locale over the thread-local [`tl`].
pub fn tl_for<'a>(code: &str, source: &'a str) -> &'a str {
    match I18N.from_code(code) {
        Some(lang) => I18N.t(lang, source),
        None => source,
    }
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
    fn app_catalog_translations_come_from_tsv() {
        // Seeded from the legacy hand table (crates/djcraft-core/src/i18n.rs).
        assert_eq!(tl_for("de", "Deck A (Left)"), "Deck A (Links)");
        assert_eq!(tl_for("fr", "Hot Cues"), "Points Cue");
        assert_eq!(tl_for("es", "PLAY"), "PLAY");
        assert_eq!(tl_for("de", "PLAY"), "START");
        assert_eq!(tl_for("ja", "BPM Grid Sync"), "BPM グリッド同期 (SYNC)");
        // Omitted rows fall back to English, as the legacy catch-alls did.
        assert_eq!(
            tl_for(
                "ja",
                "Battle Mixer (3-Band EQ, Faders, Magnetic Crossfader)"
            ),
            "Battle Mixer (3-Band EQ, Faders, Magnetic Crossfader)"
        );
        // Deck C/D keep their legacy short fallbacks for ja/ko/zh.
        assert_eq!(tl_for("zh", "Deck C (Left 2)"), "Deck C");
        assert_eq!(tl_for("ko", "Deck D (Right 2)"), "Deck D");
        // Unknown locale codes fall back to the source text.
        assert_eq!(tl_for("xx-none", "Loop Roll"), "Loop Roll");
        // The seeded catalogs are well-formed.
        assert!(check_all_problems().is_empty());
        assert!(set_shared_lang("de"));
    }
}
