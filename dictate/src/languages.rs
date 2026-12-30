//! Languages of speech. No language is special: the user lists the ones he speaks, and all of them
//! may be mixed.

use std::collections::HashSet;

/// Offered in the settings, as BCP-47 codes. Others can be entered. The first one of a language is
/// sent to services that want a region where the user gave none.
pub const OFFERED: &[&str] = &[
    "af-ZA", "am-ET", "ar-EG", "ar-SA", "as-IN", "ast-ES", "az-AZ", "ba-RU", "be-BY", "bg-BG", "bn-BD", "bn-IN", "br-FR", "bs-BA",
    "ca-ES", "ceb-PH", "ckb-IQ", "cs-CZ", "cy-GB", "da-DK", "de-DE", "el-GR", "en-US", "en-GB", "en-AU", "en-IN", "es-ES", "es-419",
    "es-US", "et-EE", "eu-ES", "fa-IR", "ff-SN", "fi-FI", "fil-PH", "fo-FO", "fr-FR", "fr-CA", "fy-NL", "ga-IE", "gl-ES", "gu-IN",
    "ha-NG", "haw-US", "he-IL", "hi-IN", "hr-HR", "ht-HT", "hu-HU", "hy-AM", "id-ID", "ig-NG", "is-IS", "it-IT", "ja-JP", "jv-ID",
    "ka-GE", "kab-DZ", "kea-CV", "kk-KZ", "km-KH", "kn-IN", "ko-KR", "kok-IN", "ku-TR", "ky-KG", "lb-LU", "lg-UG", "ln-CD", "lo-LA",
    "lt-LT", "luo-KE", "lv-LV", "mg-MG", "mi-NZ", "mk-MK", "ml-IN", "mn-MN", "mr-IN", "ms-MY", "mt-MT", "my-MM", "nb-NO", "ne-NP",
    "nl-NL", "nso-ZA", "ny-MW", "oc-FR", "or-IN", "pa-IN", "pl-PL", "ps-AF", "pt-BR", "pt-PT", "ro-RO", "ru-RU", "rup-BG", "rw-RW",
    "sat-IN", "sd-Arab-IN", "si-LK", "sk-SK", "sl-SI", "sn-ZW", "so-SO", "sq-AL", "sr-RS", "su-ID", "sv-SE", "sw-KE", "ta-IN", "te-IN",
    "tg-TJ", "th-TH", "tk-TM", "tn-ZA", "tr-TR", "tt-RU", "ug-CN", "uk-UA", "ur-PK", "uz-UZ", "vi-VN", "wo-SN", "xh-ZA", "yo-NG",
    "cmn-Hans-CN", "cmn-Hant-TW", "yue-Hant-HK", "zu-ZA",
];

/// ISO 639 code without region, spelled in one way.
pub fn base(code: &str) -> &str {
    let mut parts = code.split(['-', '_']);
    match parts.next().unwrap_or(code) {
        "zh" if parts.any(|p| p == "HK" || p == "yue") => "yue",
        "cmn" => "zh",
        "nb" | "nn" => "no",
        "tl" => "fil",
        "iw" => "he",
        "jw" => "jv",
        base => base,
    }
}

/// The code with a region.
pub fn with_region(code: &str) -> &str {
    let known = OFFERED.contains(&code) || code.contains(['-', '_']) && base(code) != "zh" && base(code) != "yue";
    if known { code } else { OFFERED.iter().find(|o| base(o) == base(code)).copied().unwrap_or(code) }
}

const GEMINI: &str = "af am ar as az be bg bn bs ca ceb cs da de el en es et fa fi fil fr gl gu ha he hi hr hu hy id is it ja jv ka kea \
    kk km kn ko ky ln lt lv mk ml mn mr ms mt my no ne nl or pa pl pt ro ru rup sd sk sl sr sv sw te tg th tr uk uz vi yue zh";
const GROK: &str = "ar bg bs ca cs da de el en es fa fi fil fr hi hr hu id it ja ko mk ms no nl pl pt ro ru sk sv th tr uk ur vi yue zh";
const NOVA: &str = "ab ady af ak am ar as az be bg bn brx bs ca ckb cs cy da dav de dv el en es et eu fa fi fr fy gl gu ha he hi hr hu hy \
    id is it ja ka kab kbd kk kln kmr kn ko kok ks ky lg lt luo lv mhr mk ml mn mr ms ne nl no nr or pa pl ps pt ro ru rw sat sd si \
    sk sl sq sr sv sw ta te th fil tn tr ug uk ur uz ve vi xh yo yue zh zu";
const DEEPGRAM_MIXED: &str = "af ar be bg bn bs ca cs da de el en es et fa fi fr gl gu he hi hr hu id it ja kn ko lt lv mk mr ms nl no pl \
    pt ro ru sk sl sr sv ta te th fil tr uk vi xh yue zh zu";
const FLUX_1: &str = "de en es fr hi it ja nl pt ru";
const SCRIBE: &str = "af am ar as ast az be bg bn bs ca ceb cs cy da de el en es et fa ff fi fil fr ga gl gu ha he hi hr hu hy id ig is it \
    ja jv ka kea kk km kn ko ku ky lb lg ln lo lt luo lv mi mk ml mn mr ms mt my ne nl no nso ny oc or pa pl ps pt ro ru sd si sk \
    sl sn so sr sv sw ta te tg th tr uk umb ur uz vi wo xh yue zh zu";
const SONIOX: &str = "af ar az be bg bn bs ca cs cy da de el en es et eu fa fi fr gl gu he hi hr hu id it ja kk kn ko lt lv mk ml mr ms \
    nl no pa pl pt ro ru sk sl sq sr sv sw ta te th fil tr uk ur vi zh";
const COHERE: &str = "ar de el en es fr it ja ko nl pl pt vi zh";
const QWEN: &str = "ar cs da de el en es fa fi fil fr hi hu id it ja ko mk ms nl pl pt ro ru sv th tr vi yue zh";
const WHISPER: &str = "af am ar as az ba be bg bn bo br bs ca cs cy da de el en es et eu fa fi fo fr gl gu ha haw he hi hr ht hu hy id is \
    it ja jv ka kk km kn ko la lb ln lo lt lv mg mi mk ml mn mr ms mt my ne nl no oc pa pl ps pt ro ru sa sd si sk sl sn so sq sr su \
    sv sw ta te tg th tk fil tr tt uk ur uz vi yi yo yue zh";

/// Languages that a model recognizes, and those that it can mix. None: its makers publish no list.
fn table(model: &str) -> Option<(&'static str, &'static str)> {
    Some(match model {
        "gemini-3.5-transcribe-live" | "gemini-transcribe-live-1" => (GEMINI, GEMINI),
        "grok-voice-transcribe-2.0" => (GROK, GROK),
        "nova-3" => (NOVA, DEEPGRAM_MIXED),
        "flux-general-multi-v1.5" => (DEEPGRAM_MIXED, DEEPGRAM_MIXED),
        "flux-general-multi" => (FLUX_1, FLUX_1),
        "scribe_v3_live" | "scribe_v2_realtime" => (SCRIBE, SCRIBE),
        "stt-rt-v6" | "stt-rt-v5" => (SONIOX, SONIOX),
        crate::catalog::COHERE | crate::catalog::COHERE_NANO => (COHERE, COHERE),
        crate::catalog::QWEN => (QWEN, QWEN),
        crate::catalog::WHISPER => (WHISPER, WHISPER),
        _ => return None,
    })
}

/// Whether nothing is known about the languages of a model.
pub fn is_unlisted(model: &str) -> bool {
    table(model).is_none()
}

/// Whether a model can recognize `language` while the user speaks `count` languages.
pub fn supports(model: &str, language: &str, count: usize) -> bool {
    if model.starts_with("gpt-") {
        // OpenAI refuses other codes, and publishes no list of its languages.
        return matches!(base(language), "yue") || base(language).len() == 2;
    }
    table(model).is_none_or(|(all, mixed)| (if count > 1 { mixed } else { all }).split_whitespace().any(|l| l == base(language)))
}

/// Number of different languages, whatever their regions.
pub fn count(languages: &[String]) -> usize {
    languages.iter().map(|l| base(l)).collect::<HashSet<_>>().len()
}

/// Languages of the user, each once, that the model can recognize together.
pub fn usable<'a>(model: &str, languages: &'a [String]) -> Vec<&'a str> {
    let mut bases = Vec::new();
    for language in languages {
        if !bases.contains(&base(language)) {
            bases.push(base(language));
        }
    }
    let count = bases.len();
    bases.retain(|l| supports(model, l, count));
    bases
}

/// Languages that are written with Latin letters.
const LATIN: &str = "af ak ast az bs br ca ceb cs cy da dav de en es et eu ff fi fil fo fr fy ga gl ha haw hr ht hu id ig is it jv kab \
    kea kln kmr ku la lb lg ln lt luo lv mg mi ms mt nl no nr nso ny oc pl pt ro rup rw sk sl sn so sq su sv sw tk tn tr umb uz ve vi \
    wo xh yo zu";

/// Writing system of a letter that tells languages apart, with the languages that use it.
const SCRIPTS: &[(std::ops::RangeInclusive<char>, &[&str])] = &[
    ('\u{0370}'..='\u{03ff}', &["el"]),
    ('\u{0400}'..='\u{052f}', &["ru", "uk", "bg", "sr", "mk", "be", "kk", "ky", "mn", "tg", "ba", "tt", "uz", "az", "bs", "ab", "ady", "kbd", "mhr"]),
    ('\u{0530}'..='\u{058f}', &["hy"]),
    ('\u{0590}'..='\u{05ff}', &["he", "yi"]),
    ('\u{0600}'..='\u{06ff}', &["ar", "fa", "ur", "ps", "sd", "ckb", "ku", "ug", "ks", "pa", "ms", "az", "ha"]),
    ('\u{0780}'..='\u{07bf}', &["dv"]),
    ('\u{0900}'..='\u{097f}', &["hi", "mr", "ne", "sa", "kok", "brx", "sd", "ks", "sat"]),
    ('\u{0980}'..='\u{09ff}', &["bn", "as"]),
    ('\u{0a00}'..='\u{0a7f}', &["pa"]),
    ('\u{0a80}'..='\u{0aff}', &["gu"]),
    ('\u{0b00}'..='\u{0b7f}', &["or"]),
    ('\u{0b80}'..='\u{0bff}', &["ta"]),
    ('\u{0c00}'..='\u{0c7f}', &["te"]),
    ('\u{0c80}'..='\u{0cff}', &["kn"]),
    ('\u{0d00}'..='\u{0d7f}', &["ml"]),
    ('\u{0d80}'..='\u{0dff}', &["si"]),
    ('\u{0e00}'..='\u{0e7f}', &["th"]),
    ('\u{0e80}'..='\u{0eff}', &["lo"]),
    ('\u{0f00}'..='\u{0fff}', &["bo"]),
    ('\u{1000}'..='\u{109f}', &["my"]),
    ('\u{10a0}'..='\u{10ff}', &["ka"]),
    ('\u{1200}'..='\u{137f}', &["am"]),
    ('\u{1780}'..='\u{17ff}', &["km"]),
    ('\u{3040}'..='\u{30ff}', &["ja"]),
    ('\u{4e00}'..='\u{9fff}', &["zh", "yue", "ja"]),
    ('\u{ac00}'..='\u{d7a3}', &["ko"]),
];

/// Whether a text has letters that none of the languages use. False if a language is not in the
/// table and could use them.
pub fn is_foreign(text: &str, languages: &[String]) -> bool {
    let listed = |l: &str| LATIN.split_whitespace().any(|x| x == l) || SCRIPTS.iter().any(|(_, users)| users.contains(&l));
    !languages.is_empty()
        && languages.iter().all(|l| listed(base(l)))
        && text.chars().any(|c| SCRIPTS.iter().any(|(range, users)| range.contains(&c) && !languages.iter().any(|l| users.contains(&base(l)))))
}

/// Whether the letters of a language tell it apart from most others.
pub fn has_own_script(language: &str) -> bool {
    SCRIPTS.iter().any(|(_, users)| users.contains(&base(language)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(codes: &[&str]) -> Vec<String> {
        codes.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn inv02_codes_are_unified() {
        for (code, unified) in [("cmn-Hans-CN", "zh"), ("zh-TW", "zh"), ("zh-HK", "yue"), ("yue-Hant-HK", "yue"), ("nb-NO", "no"), ("tl", "fil"), ("pt_BR", "pt")] {
            assert_eq!(base(code), unified);
        }
        assert_eq!([with_region("de"), with_region("zh-CN"), with_region("de-AT"), with_region("tlh")], ["de-DE", "cmn-Hans-CN", "de-AT", "tlh"]);
    }

    #[test]
    fn inv02_every_catalog_model_takes_every_offered_language_or_says_so() {
        for provider in crate::catalog::PROVIDERS {
            for model in provider.models {
                for language in OFFERED {
                    let usable = usable(model, &list(&[language])).len();
                    assert_eq!(usable == 1, supports(model, language, 1), "{model} {language}");
                }
            }
        }
    }

    #[test]
    fn inv02_a_language_that_cannot_be_mixed_is_reported() {
        assert!(supports("nova-3", "sw-KE", 1) && !supports("nova-3", "sw-KE", 2));
        assert_eq!(usable("nova-3", &list(&["sw-KE", "de-DE", "de-AT"])), ["de"]);
        assert_eq!(usable("gpt-live-transcribe", &list(&["ceb-PH", "de-DE", "yue-Hant-HK"])), ["de", "yue"]);
        assert_eq!(usable("my-own", &list(&["sw-KE", "de-DE"])), ["sw", "de"]);
    }

    #[test]
    fn inv02_the_default_local_model_knows_the_languages() {
        use crate::catalog::{COHERE, LOCAL, WHISPER, provider};
        let default = |codes: &[&str]| provider(LOCAL).unwrap().default_model(&list(codes));
        assert_eq!(default(&[]), COHERE);
        assert_eq!(default(&["ja-JP", "pt-BR", "cmn-Hans-CN"]), COHERE);
        assert_eq!(default(&["ja-JP", "ru-RU"]), WHISPER, "one unknown language is enough");
        assert_eq!(default(&["tlh"]), WHISPER);
    }

    #[test]
    fn inv02_foreign_letters() {
        assert!(is_foreign("五年黑了。", &list(&["ko", "en"])));
        assert!(is_foreign("これは", &list(&["ko-KR", "en-US"])));
        assert!(is_foreign("오늘", &list(&["de", "fr"])));
        assert!(!is_foreign("오늘 deploy했어, café?", &list(&["ko", "en"])));
        assert!(!is_foreign("Сәлем नमस्ते", &list(&["kk", "ne"])));
        assert!(!is_foreign("五年", &[]), "without a choice every language is fine");
        assert!(!is_foreign("ⵜⴰ 五", &list(&["tlh"])), "nothing is known about this language");
    }
}
