use std::{collections::BTreeMap, sync::LazyLock};
use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
include!(concat!(env!("OUT_DIR"), "/packs.rs"));
const ENGLISH: usize = 1;
static FALLBACK: LazyLock<Lang> = LazyLock::new(|| Lang::new("en"));
pub const NAMES: [&str; 17] = [
    "한국어",
    "English",
    "日本語",
    "简体中文",
    "繁體中文",
    "Español",
    "Português",
    "Français",
    "Deutsch",
    "Filipino",
    "Tiếng Việt",
    "Русский",
    "Polski",
    "Bahasa Indonesia",
    "Bahasa Melayu",
    "Türkçe",
    "ไทย",
];
pub fn system() -> String {
    let mut out = [0u16; 85];
    // SAFETY: a Windows UI language ID is a valid default-sort LCID. The output length matches the writable array.
    let n = unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, out.as_mut_ptr(), 85, 0) };
    if n < 2 {
        return "en".into();
    }
    String::from_utf16_lossy(&out[..n as usize - 1])
}
fn resolve(name: &str) -> usize {
    let lang = name.trim().to_ascii_lowercase().replace('_', "-");
    let code = match lang.split('-').next().unwrap_or_default() {
        "tl" => "fil",
        "zh" if lang
            .split('-')
            .any(|p| matches!(p, "hant" | "hk" | "tw" | "mo")) =>
        {
            "zh-tw"
        }
        "zh" => "zh-cn",
        v => v,
    };
    PACKS
        .iter()
        .position(|(k, _)| *k == code)
        .unwrap_or(ENGLISH)
}
#[derive(Clone)]
pub struct Lang {
    pub idx: usize,
    pub automatic: bool,
    strings: BTreeMap<String, String>,
}
impl Lang {
    pub fn new(pref: &str) -> Self {
        let automatic = pref.is_empty() || pref == "auto";
        let idx = if automatic {
            resolve(&system())
        } else {
            resolve(pref)
        };
        Self {
            idx,
            automatic,
            strings: serde_json::from_str(PACKS[idx].1).expect("verified localization pack"),
        }
    }
    pub fn menu_index(&self) -> usize {
        if self.automatic { 0 } else { self.idx + 1 }
    }
    fn lookup(&self, key: &str) -> Option<&str> {
        self.strings
            .get(key)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
    }
    pub fn t(&self, key: &str) -> &str {
        self.lookup(key)
            .or_else(|| FALLBACK.lookup(key))
            .unwrap_or("—")
    }
    pub fn tip(&self, key: &str, v: &str) -> String {
        self.t(key).replace("{0}", v)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_windows_tags() {
        for (input, expected) in [
            ("ko-KR", "ko"),
            ("zh-Hant-HK", "zh-tw"),
            ("zh_SG", "zh-cn"),
            ("zh-MO", "zh-tw"),
            ("zh-Hans", "zh-cn"),
            ("tl-PH", "fil"),
            ("fil-PH", "fil"),
            ("pt-BR", "pt"),
            ("fr-CA", "fr"),
            ("xx", "en"),
        ] {
            assert_eq!(PACKS[resolve(input)].0, expected);
        }
    }
    #[test]
    fn english_covers_unsupported_languages_and_missing_text() {
        assert_eq!(PACKS[ENGLISH].0, "en");
        let fallback = Lang::new("xx-YY");
        assert_eq!(fallback.t("language.label"), "Language");
        assert_eq!(fallback.menu_index(), ENGLISH + 1);
        let mut lang = Lang::new("ko");
        lang.strings.remove("language.label");
        lang.strings.insert("contextTip".into(), "  ".into());
        assert_eq!(lang.t("language.label"), "Language");
        assert_eq!(
            lang.tip("contextTip", "8K"),
            fallback.tip("contextTip", "8K")
        );
        assert_eq!(lang.t("settings.title"), "설정");
    }
    #[test]
    fn parity() {
        let en = Lang::new("en");
        assert_eq!(NAMES.len(), PACKS.len());
        for (index, (code, _)) in PACKS.iter().enumerate() {
            let lang = Lang::new(code);
            assert_eq!(lang.idx, index);
            assert!(lang.strings.keys().eq(en.strings.keys()));
            for (key, value) in &lang.strings {
                assert!(
                    !value.trim().is_empty() && !value.contains('\u{fffd}'),
                    "{code} {key}"
                );
                for tag in ["{0}", "{1}", "{2}", "{3}"] {
                    assert_eq!(
                        value.matches(tag).count(),
                        en.t(key).matches(tag).count(),
                        "{code} {key} {tag}"
                    );
                }
            }
            for key in [
                "installed",
                "pins",
                "autoUpdate",
                "mtpTip",
                "contextTip",
                "autoLlama",
                "autoLlamaTip",
                "modelUpgrade",
                "modelUpgradeHint",
                "updatedModel",
                "cleanupFailed",
                "rollback",
                "account.usage",
                "account.details",
                "engine.anis.invalidFolder",
                "library.hfHint",
                "anis.login",
                "mtpOn",
                "warmup",
                "language.auto",
                "models.e2b.description",
                "account.login",
                "action.download",
            ] {
                assert!(lang.lookup(key).is_some(), "{code} {key}");
            }
        }
    }
}
