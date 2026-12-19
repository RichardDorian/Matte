//! Translations for the system's programs (docs/i18n-plan.md).
//!
//! The text in the code is English, and English is what is shown when a
//! language has no translation for it. Rust code marks the text the viewer
//! reads with the same syntax as Slint's `@tr`, so one catalogue and one
//! extractor serve both:
//!
//! ```
//! use matte_i18n::{tr, trn};
//! let name = "Files";
//! let s: String = tr!("Couldn't install {}. Try again later.", name);
//! let s: String = tr!("Menu" => "Open");          // with a context
//! let s: String = trn!("{n} app" | "{n} apps" % 3);
//! ```
//!
//! The catalogues (`po/<language>.po`) are built into the program. The
//! language is one for the process, set with [`set_language`] from the
//! settings; Slint's half is selected by `matte-app` with the same tag.

mod format;
mod plural;

pub use format::fill;
pub use plural::Rule;

use std::collections::BTreeMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// The language the text in the code is written in.
pub const SOURCE: &str = "en";

/// A made-up language for development: the English text with its letters
/// accented and a third longer, to find text that isn't marked for
/// translation and labels that are cut.
pub const PSEUDO: &str = "en-XA";

/// A language's catalogue, built in by `build.rs`.
pub(crate) struct Catalogue {
    tag: &'static str,
    plural: &'static str,
    /// (context, English text, its forms), sorted by (context, text).
    entries: &'static [(&'static str, &'static str, &'static [&'static str])],
}

include!(concat!(env!("OUT_DIR"), "/catalogues.rs"));

/// The selected catalogue's index; `ENGLISH` or `PSEUDO_INDEX` for none.
static CURRENT: AtomicUsize = AtomicUsize::new(ENGLISH);
const ENGLISH: usize = usize::MAX;
const PSEUDO_INDEX: usize = usize::MAX - 1;

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        CATALOGUES
            .iter()
            .map(|c| Rule::parse(c.plural).unwrap_or(Rule::Num(0)))
            .collect()
    })
}

/// The languages there are, English first: tags, as `set_language` takes
/// them. The pseudo-language is left out.
pub fn languages() -> Vec<&'static str> {
    std::iter::once(SOURCE)
        .chain(CATALOGUES.iter().map(|c| c.tag))
        .collect()
}

/// The language `wanted` is shown in: itself if there is a catalogue for
/// it, else its base language (`pt-BR` → `pt`), else English. `None` or an
/// empty tag is English.
pub fn resolve(wanted: Option<&str>) -> &'static str {
    let Some(wanted) = wanted.map(str::trim).filter(|w| !w.is_empty()) else {
        return SOURCE;
    };
    if wanted.eq_ignore_ascii_case(PSEUDO) {
        return PSEUDO;
    }
    let norm = |t: &str| t.replace('_', "-").to_ascii_lowercase();
    let w = norm(wanted);
    let base = |t: &str| t.split('-').next().unwrap_or("").to_string();
    CATALOGUES
        .iter()
        .find(|c| norm(c.tag) == w)
        .or_else(|| CATALOGUES.iter().find(|c| norm(c.tag) == base(&w)))
        .map(|c| c.tag)
        .unwrap_or(SOURCE)
}

/// Show text in `wanted` (as [`resolve`] chooses) from now on, in this
/// process. Returns the tag chosen, which Slint's bundled translations
/// are selected with.
pub fn set_language(wanted: Option<&str>) -> &'static str {
    let tag = resolve(wanted);
    let index = match tag {
        SOURCE => ENGLISH,
        PSEUDO => PSEUDO_INDEX,
        _ => CATALOGUES
            .iter()
            .position(|c| c.tag == tag)
            .unwrap_or(ENGLISH),
    };
    CURRENT.store(index, Ordering::Relaxed);
    tag
}

/// The language text is shown in.
pub fn language() -> &'static str {
    match CURRENT.load(Ordering::Relaxed) {
        ENGLISH => SOURCE,
        PSEUDO_INDEX => PSEUDO,
        i => CATALOGUES.get(i).map_or(SOURCE, |c| c.tag),
    }
}

/// The current catalogue's forms of (context, text), if it has them.
fn lookup(ctx: &str, id: &str) -> Option<(usize, &'static [&'static str])> {
    let i = CURRENT.load(Ordering::Relaxed);
    Some((i, CATALOGUES.get(i)?.find(ctx, id)?))
}

impl Catalogue {
    fn find(&self, ctx: &str, id: &str) -> Option<&'static [&'static str]> {
        let at = self
            .entries
            .binary_search_by(|e| (e.0, e.1).cmp(&(ctx, id)))
            .ok()?;
        Some(self.entries[at].2)
    }

    /// The form of `one` for `n`, by `rule`.
    fn plural(&self, rule: &Rule, ctx: &str, one: &str, n: i64) -> Option<&'static str> {
        let forms = self.find(ctx, one)?;
        let form = rule.eval(n).clamp(0, forms.len() as i64 - 1) as usize;
        forms.get(form).copied()
    }
}

fn pseudo() -> bool {
    CURRENT.load(Ordering::Relaxed) == PSEUDO_INDEX
}

/// `id` in the current language, its placeholders filled. What [`tr!`]
/// calls.
pub fn translate(ctx: &str, id: &str, args: &[&dyn Display]) -> String {
    match lookup(ctx, id) {
        Some((_, forms)) if !forms.is_empty() => fill(forms[0], args, None),
        _ if pseudo() => fill(&pseudo_text(id), args, None),
        _ => fill(id, args, None),
    }
}

/// The form of `one`/`many` for `n` in the current language. What
/// [`trn!`] calls.
pub fn translate_plural(ctx: &str, one: &str, many: &str, n: i64, args: &[&dyn Display]) -> String {
    let i = CURRENT.load(Ordering::Relaxed);
    if let Some(text) = CATALOGUES
        .get(i)
        .and_then(|c| c.plural(&rules()[i], ctx, one, n))
    {
        return fill(text, args, Some(n));
    }
    let english = if n == 1 { one } else { many };
    if pseudo() {
        return fill(&pseudo_text(english), args, Some(n));
    }
    fill(english, args, Some(n))
}

/// Translate text the viewer reads.
///
/// `tr!("Text")`, `tr!("Copied {} of {}", done, all)`,
/// `tr!("Context" => "Text")`. The text must be a literal: the extractor
/// reads it from the code.
#[macro_export]
macro_rules! tr {
    ($ctx:literal => $text:literal $(, $arg:expr)* $(,)?) => {
        $crate::translate($ctx, $text, &[$(&$arg as &dyn ::std::fmt::Display),*])
    };
    ($text:literal $(, $arg:expr)* $(,)?) => {
        $crate::translate("", $text, &[$(&$arg as &dyn ::std::fmt::Display),*])
    };
}

/// Translate text that depends on a count: `trn!("{n} app" | "{n} apps" %
/// count)`, with arguments after the count and a context as in [`tr!`].
#[macro_export]
macro_rules! trn {
    ($ctx:literal => $one:literal | $many:literal % $n:expr $(, $arg:expr)* $(,)?) => {
        $crate::translate_plural(
            $ctx, $one, $many, ($n) as i64,
            &[$(&$arg as &dyn ::std::fmt::Display),*],
        )
    };
    ($one:literal | $many:literal % $n:expr $(, $arg:expr)* $(,)?) => {
        $crate::translate_plural(
            "", $one, $many, ($n) as i64,
            &[$(&$arg as &dyn ::std::fmt::Display),*],
        )
    };
}

/// Mark text for the extractor without translating it here: for a table
/// of English text translated where it is shown, with [`translate`].
#[macro_export]
macro_rules! tr_noop {
    ($text:literal) => {
        $text
    };
}

/// The entry of `by_language` (keys are BCP 47 tags) for `language`: its
/// own, else its base language's (`pt-BR` → `pt`). For text that comes
/// with its translations, like an app's name in its manifest.
pub fn pick<'a, T>(by_language: &'a BTreeMap<String, T>, language: &str) -> Option<&'a T> {
    let norm = |t: &str| t.replace('_', "-").to_ascii_lowercase();
    let want = norm(language);
    let base = want.split('-').next().unwrap_or("").to_string();
    by_language
        .iter()
        .find(|(k, _)| !k.is_empty() && norm(k) == want)
        .or_else(|| by_language.iter().find(|(k, _)| !k.is_empty() && norm(k) == base))
        .map(|(_, v)| v)
}

/// Whether `tag` reads as a BCP 47 language tag: "fr", "pt-BR", "zh-Hant".
pub fn is_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let lang = parts.next().unwrap_or("");
    (2..=3).contains(&lang.len())
        && lang.bytes().all(|c| c.is_ascii_alphabetic())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_alphanumeric()))
}

/// The pseudo-language's version of `text`: letters accented, a third
/// longer, in brackets. Placeholders are kept as they are.
pub fn pseudo_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2 + 8);
    out.push('[');
    let mut in_placeholder = false;
    let mut letters = 0usize;
    for c in text.chars() {
        match c {
            '{' => in_placeholder = true,
            '}' => in_placeholder = false,
            _ => {}
        }
        if in_placeholder || c == '}' {
            out.push(c);
            continue;
        }
        if c.is_alphabetic() {
            letters += 1;
        }
        out.push(accent(c));
    }
    for _ in 0..letters.div_ceil(3) {
        out.push('·');
    }
    out.push(']');
    out
}

fn accent(c: char) -> char {
    const FROM: &str = "aceinorsuyzACEINORSUYZ";
    const TO: &str = "åçéîñöŕšüýžÅÇÉÎÑÖŔŠÜÝŽ";
    FROM.chars()
        .position(|f| f == c)
        .and_then(|i| TO.chars().nth(i))
        .unwrap_or(c)
}

/// A language's name, written in itself, for the language list. The
/// tag itself for one this table doesn't know.
pub fn endonym(tag: &str) -> &str {
    match tag {
        "en" => "English",
        "fr" => "Français",
        "de" => "Deutsch",
        "es" => "Español",
        "it" => "Italiano",
        "nl" => "Nederlands",
        "pt" => "Português",
        "pt-BR" => "Português (Brasil)",
        "pl" => "Polski",
        "sv" => "Svenska",
        "da" => "Dansk",
        "nb" => "Norsk bokmål",
        "fi" => "Suomi",
        "cs" => "Čeština",
        "ru" => "Русский",
        "uk" => "Українська",
        "el" => "Ελληνικά",
        "tr" => "Türkçe",
        "ja" => "日本語",
        "ko" => "한국어",
        "zh" | "zh-CN" => "简体中文",
        "zh-TW" => "繁體中文",
        PSEUDO => "Pseudo (en-XA)",
        other => other,
    }
}

/// The current language's decimal separator.
pub fn decimal_separator() -> char {
    let base = language().split('-').next().unwrap_or("");
    match base {
        "fr" | "de" | "es" | "it" | "nl" | "pt" | "pl" | "sv" | "da" | "nb" | "fi" | "cs"
        | "ru" | "uk" | "el" | "tr" => ',',
        _ => '.',
    }
}

/// `value` with `digits` decimals and the current language's separator:
/// "44.1", "44,1".
pub fn decimal(value: f64, digits: usize) -> String {
    let s = format!("{value:.digits$}");
    match decimal_separator() {
        '.' => s,
        sep => s.replace('.', &sep.to_string()),
    }
}

/// Whether the current language writes the time on a 24-hour clock.
pub fn clock_24h() -> bool {
    language() != SOURCE && language() != PSEUDO
}

/// A key to sort names by, the way a viewer expects in any language:
/// case and accents ignored ("Écran" next to "ecran"), then the name
/// itself so the order is stable.
pub fn sort_key(name: &str) -> (String, String) {
    use unicode_normalization::char::is_combining_mark;
    use unicode_normalization::UnicodeNormalization;
    let folded = name
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect();
    (folded, name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The language is one for the process: tests that change it hold this.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn english_is_the_text_itself() {
        let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_language(None);
        assert_eq!(language(), "en");
        assert_eq!(
            tr!("Couldn't install {}.", "Files"),
            "Couldn't install Files."
        );
        assert_eq!(trn!("{n} app" | "{n} apps" % 1), "1 app");
        assert_eq!(trn!("{n} app" | "{n} apps" % 0), "0 apps");
        assert_eq!(tr!("Menu" => "Open"), "Open");
    }

    #[test]
    fn unknown_languages_fall_back_to_english() {
        let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(resolve(Some("xx-YY")), "en");
        assert_eq!(resolve(Some("")), "en");
        assert_eq!(resolve(Some("en-XA")), PSEUDO);
        for c in CATALOGUES {
            assert_eq!(resolve(Some(c.tag)), c.tag);
            // A regional variant without its own catalogue: the base one.
            if !c.tag.contains('-') {
                assert_eq!(resolve(Some(&format!("{}-ZZ", c.tag))), c.tag);
                assert_eq!(resolve(Some(&format!("{}_ZZ", c.tag))), c.tag);
            }
        }
        set_language(Some("xx"));
        assert_eq!(language(), "en");
    }

    #[test]
    fn pseudo_language_accents_and_lengthens() {
        let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_language(Some(PSEUDO));
        let s = tr!("Settings for {}", "Ana");
        assert_eq!(s, "[Šéttîñgš föŕ Ana····]");
        set_language(None);
    }

    #[test]
    fn every_catalogue_has_a_rule_and_sorted_entries() {
        for (c, rule) in CATALOGUES.iter().zip(rules()) {
            assert!(Rule::parse(c.plural).is_some(), "{}: plural rule", c.tag);
            assert!(rule.eval(1) >= 0);
            assert!(c
                .entries
                .windows(2)
                .all(|w| (w[0].0, w[0].1) < (w[1].0, w[1].1)));
        }
    }

    static TEST: Catalogue = Catalogue {
        tag: "pl",
        plural: "(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2)",
        entries: &[
            ("", "Open", &["Otwórz"]),
            (
                "",
                "{n} app",
                &["{n} aplikacja", "{n} aplikacje", "{n} aplikacji"],
            ),
            ("Menu", "Open", &["Otwórz menu"]),
        ],
    };

    #[test]
    fn lookups_use_the_context_and_the_rule() {
        assert_eq!(TEST.find("", "Open"), Some(&["Otwórz"][..]));
        assert_eq!(TEST.find("Menu", "Open"), Some(&["Otwórz menu"][..]));
        assert_eq!(TEST.find("", "Close"), None);
        let rule = Rule::parse(TEST.plural).unwrap();
        let form = |n| TEST.plural(&rule, "", "{n} app", n);
        assert_eq!(form(1), Some("{n} aplikacja"));
        assert_eq!(form(3), Some("{n} aplikacje"));
        assert_eq!(form(5), Some("{n} aplikacji"));
        assert_eq!(TEST.plural(&rule, "", "{n} file", 2), None);
    }

    /// The system's catalogues (po/), as every program has them.
    #[test]
    fn the_shipped_catalogues_translate() {
        let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(languages().starts_with(&["en"]));
        assert!(languages().contains(&"fr") && languages().contains(&"de"));
        assert_eq!(set_language(Some("fr-CA")), "fr");
        assert_eq!(tr!("Settings"), "Réglages");
        assert_eq!(tr!("Month" => "May"), "mai");
        assert_eq!(tr!("Month, short" => "May"), "mai");
        // French: 0 and 1 take the singular.
        assert_eq!(trn!("{n} app" | "{n} apps" % 0), "0 app");
        assert_eq!(trn!("{n} app" | "{n} apps" % 2), "2 apps");
        assert_eq!(decimal(44.1, 1), "44,1");
        assert!(clock_24h());
        // Not in the catalogue: English.
        assert_eq!(tr!("A text no catalogue has"), "A text no catalogue has");
        set_language(Some("de"));
        assert_eq!(tr!("Settings"), "Einstellungen");
        set_language(None);
    }

    #[test]
    fn decimals_follow_the_language() {
        let _l = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_language(None);
        assert_eq!(decimal(44.1, 1), "44.1");
        assert!(!clock_24h());
    }

    #[test]
    fn translations_are_picked_by_tag_then_base() {
        let m: BTreeMap<String, &str> = [("", "Files"), ("fr", "Fichiers"), ("pt-BR", "Arquivos")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        assert_eq!(pick(&m, "fr"), Some(&"Fichiers"));
        assert_eq!(pick(&m, "fr-CA"), Some(&"Fichiers"));
        assert_eq!(pick(&m, "pt_BR"), Some(&"Arquivos"));
        assert_eq!(pick(&m, "pt"), None);
        assert_eq!(pick(&m, "de"), None);
        assert_eq!(pick(&m, ""), None);
        assert!(is_tag("fr") && is_tag("pt-BR") && is_tag("zh-Hant"));
        assert!(!is_tag("") && !is_tag("f") && !is_tag("fr_FR") && !is_tag("français"));
    }

    #[test]
    fn names_sort_without_case_or_accents() {
        let mut v = vec!["zèbre", "Écran", "ecran", "Abc"];
        v.sort_by_key(|s| sort_key(s));
        assert_eq!(v, ["Abc", "ecran", "Écran", "zèbre"]);
    }
}
