//! Languages of audio and subtitle tracks: files name them with ISO 639
//! codes, two letters ("fr") or three ("fre", "fra"). One key per language
//! to compare them, and a name to show.

/// (ISO 639-1, ISO 639-2 codes, English name, translated where shown), the languages films and
/// series commonly carry.
const LANGUAGES: &[(&str, &[&str], &str)] = &[
    ("en", &["eng"], matte_i18n::tr_noop!("English")),
    ("fr", &["fre", "fra"], matte_i18n::tr_noop!("French")),
    ("de", &["ger", "deu"], matte_i18n::tr_noop!("German")),
    ("es", &["spa"], matte_i18n::tr_noop!("Spanish")),
    ("it", &["ita"], matte_i18n::tr_noop!("Italian")),
    ("pt", &["por"], matte_i18n::tr_noop!("Portuguese")),
    ("nl", &["dut", "nld"], matte_i18n::tr_noop!("Dutch")),
    ("sv", &["swe"], matte_i18n::tr_noop!("Swedish")),
    ("no", &["nor", "nob", "nno"], matte_i18n::tr_noop!("Norwegian")),
    ("da", &["dan"], matte_i18n::tr_noop!("Danish")),
    ("fi", &["fin"], matte_i18n::tr_noop!("Finnish")),
    ("pl", &["pol"], matte_i18n::tr_noop!("Polish")),
    ("cs", &["cze", "ces"], matte_i18n::tr_noop!("Czech")),
    ("hu", &["hun"], matte_i18n::tr_noop!("Hungarian")),
    ("ro", &["rum", "ron"], matte_i18n::tr_noop!("Romanian")),
    ("el", &["gre", "ell"], matte_i18n::tr_noop!("Greek")),
    ("tr", &["tur"], matte_i18n::tr_noop!("Turkish")),
    ("ru", &["rus"], matte_i18n::tr_noop!("Russian")),
    ("uk", &["ukr"], matte_i18n::tr_noop!("Ukrainian")),
    ("ar", &["ara"], matte_i18n::tr_noop!("Arabic")),
    ("he", &["heb"], matte_i18n::tr_noop!("Hebrew")),
    ("hi", &["hin"], matte_i18n::tr_noop!("Hindi")),
    ("th", &["tha"], matte_i18n::tr_noop!("Thai")),
    ("vi", &["vie"], matte_i18n::tr_noop!("Vietnamese")),
    ("id", &["ind"], matte_i18n::tr_noop!("Indonesian")),
    ("ja", &["jpn"], matte_i18n::tr_noop!("Japanese")),
    ("ko", &["kor"], matte_i18n::tr_noop!("Korean")),
    ("zh", &["chi", "zho"], matte_i18n::tr_noop!("Chinese")),
];

fn find(code: &str) -> Option<&'static (&'static str, &'static [&'static str], &'static str)> {
    let c = code.trim().to_ascii_lowercase();
    // "en-US", "pt-BR": the language part.
    let c = c.split(['-', '_']).next().unwrap_or("");
    LANGUAGES
        .iter()
        .find(|(two, three, _)| *two == c || three.contains(&c))
}

/// One key per language, whatever code the file used: "fre", "fra" and
/// "fr" are all "fr". Unknown codes are kept, lower-cased.
pub fn key(code: &str) -> String {
    match find(code) {
        Some((two, _, _)) => two.to_string(),
        None => code.trim().to_ascii_lowercase(),
    }
}

/// Whether two codes name the same language (neither empty or "und").
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (key(a), key(b));
    !a.is_empty() && a != "und" && a == b
}

/// The language's name ("French"); unknown codes upper-cased, None for an
/// empty or undetermined one.
pub fn name(code: &str) -> Option<String> {
    let c = code.trim();
    if c.is_empty() || c.eq_ignore_ascii_case("und") {
        return None;
    }
    Some(
        find(c)
            .map(|l| matte_i18n::translate("", l.2, &[]))
            .unwrap_or_else(|| c.to_ascii_uppercase()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert!(same("fre", "fr") && same("fra", "FR") && same("en-US", "eng"));
        assert!(!same("und", "und") && !same("", "") && !same("eng", "fre"));
        assert_eq!(name("ger").as_deref(), Some("German"));
        assert_eq!(name("tlh").as_deref(), Some("TLH"));
        assert_eq!(name("und"), None);
    }
}
