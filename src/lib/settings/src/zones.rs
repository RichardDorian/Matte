//! Time zones (decision 0035): the ones the viewer can pick, from the
//! system's time zone data, and putting the chosen one in use.

use std::path::{Path, PathBuf};

/// The box's /etc/localtime (the root is read-only) points here; no other
/// computer's does.
const LOCALTIME: &str = "/run/localtime";

/// A time zone, as zone.tab lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    /// "America/Argentina/Buenos_Aires"
    pub id: String,
    /// "France"
    pub country: String,
    /// "FR": the country's ISO 3166 code.
    pub code: String,
    /// What part of the country it is, for a country with several:
    /// "Eastern (most areas)". Empty for the others.
    pub comment: String,
}

impl Zone {
    /// "America"
    pub fn region(&self) -> &str {
        self.id.split('/').next().unwrap_or_default()
    }

    pub fn city(&self) -> String {
        city(&self.id)
    }
}

/// "Buenos Aires" of "America/Argentina/Buenos_Aires".
pub fn city(id: &str) -> String {
    id.rsplit('/').next().unwrap_or(id).replace('_', " ")
}

fn dir() -> PathBuf {
    std::env::var_os("MATTE_ZONEINFO").map_or("/usr/share/zoneinfo".into(), PathBuf::from)
}

/// Every zone, by region, then city; none without time zone data.
pub fn list() -> Vec<Zone> {
    let read = |f| std::fs::read_to_string(dir().join(f)).unwrap_or_default();
    parse(&read("zone.tab"), &read("iso3166.tab"))
}

fn parse(zones: &str, countries: &str) -> Vec<Zone> {
    fn rows(s: &str) -> impl Iterator<Item = Vec<&str>> {
        s.lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split('\t').collect())
    }
    let name = |code: &str| {
        rows(countries)
            .find(|r| r[0] == code)
            .and_then(|r| r.get(1).map(|n| n.to_string()))
            .unwrap_or_default()
    };
    let mut out: Vec<Zone> = rows(zones)
        .filter_map(|r| {
            Some(Zone {
                id: r.get(2).filter(|z| valid(z))?.to_string(),
                country: name(r[0]),
                code: r[0].to_string(),
                comment: r.get(3).map(|c| c.to_string()).unwrap_or_default(),
            })
        })
        .collect();
    out.sort_by_cached_key(|z| (z.region().to_string(), z.city()));
    out
}

/// The countries `zones` has, (code, name), by name.
pub fn countries(zones: &[Zone]) -> Vec<(&str, &str)> {
    let mut out: Vec<(&str, &str)> = zones
        .iter()
        .filter(|z| !z.country.is_empty())
        .map(|z| (z.code.as_str(), z.country.as_str()))
        .collect();
    out.sort_by_cached_key(|c| (matte_i18n::sort_key(c.1), c.0));
    out.dedup();
    out
}

/// Country `code`'s zones, in `zones`'s order.
pub fn of_country<'a>(zones: &'a [Zone], code: &str) -> Vec<&'a Zone> {
    zones.iter().filter(|z| z.code == code).collect()
}

/// The countries where `language` (a BCP 47 tag) is spoken most, those
/// the location step offers first: a short list, the rest by name below.
pub fn countries_for_language(language: &str) -> &'static [&'static str] {
    match language {
        "pt-BR" => return &["BR", "PT"],
        "zh-TW" => return &["TW", "HK"],
        _ => {}
    }
    match language.split(['-', '_']).next().unwrap_or("") {
        "en" => &["US", "GB", "CA", "AU", "IE", "NZ", "IN", "ZA"],
        "fr" => &["FR", "BE", "CA", "CH", "LU", "MC"],
        "de" => &["DE", "AT", "CH", "LU", "LI"],
        "es" => &["ES", "MX", "AR", "CO", "CL", "PE", "US"],
        "it" => &["IT", "CH", "SM"],
        "nl" => &["NL", "BE"],
        "pt" => &["PT", "BR"],
        "pl" => &["PL"],
        "sv" => &["SE", "FI"],
        "da" => &["DK"],
        "nb" => &["NO"],
        "fi" => &["FI"],
        "cs" => &["CZ"],
        "ru" => &["RU", "BY", "KZ"],
        "uk" => &["UA"],
        "el" => &["GR", "CY"],
        "tr" => &["TR", "CY"],
        "ja" => &["JP"],
        "ko" => &["KR"],
        "zh" => &["CN", "SG"],
        _ => &[],
    }
}

/// A zone's name, and nothing that leads out of the data's folder.
fn valid(id: &str) -> bool {
    !id.is_empty()
        && id.split('/').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-+".contains(&b))
        })
}

/// Use zone `id` (`None`: UTC) in this process, and in those started from
/// now on. Only on the box: elsewhere, the computer's own zone stays.
pub fn apply(id: Option<&str>) {
    let on_box =
        std::fs::read_link("/etc/localtime").is_ok_and(|l| l == Path::new("../run/localtime"));
    if !on_box {
        return;
    }
    if let Err(e) = link(&dir(), Path::new(LOCALTIME), id) {
        log::error!("time zone: {e}");
    }
    extern "C" {
        fn tzset();
    }
    // Reads /etc/localtime again, under the C library's own lock.
    unsafe { tzset() };
}

/// Point `at` to the zone's file; nothing there is UTC.
fn link(zones: &Path, at: &Path, id: Option<&str>) -> std::io::Result<()> {
    let file = id
        .filter(|z| valid(z))
        .map(|z| zones.join(z))
        .filter(|f| f.is_file());
    let Some(file) = file else {
        if let Some(id) = id {
            log::warn!("time zone: {id} isn't known: UTC");
        }
        return match std::fs::remove_file(at) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    };
    let tmp = at.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(file, &tmp)?;
    std::fs::rename(&tmp, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_by_region_and_city_with_their_country() {
        let l = parse(
            "# comment\nFR\t+4852+00220\tEurope/Paris\nAR\t-3436-05827\tAmerica/Argentina/Buenos_Aires\tBuenos Aires (BA, CF)\nDE\t+5230+01322\tEurope/Berlin\tmost of Germany\nXX\t+0\t../../etc/passwd\nbad\n",
            "# comment\nFR\tFrance\nDE\tGermany\nAR\tArgentina\n",
        );
        let got: Vec<_> = l
            .iter()
            .map(|z| (z.region(), z.city(), z.country.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("America", "Buenos Aires".into(), "Argentina"),
                ("Europe", "Berlin".into(), "Germany"),
                ("Europe", "Paris".into(), "France"),
            ]
        );
        assert_eq!(l[0].code, "AR");
        assert_eq!(l[0].comment, "Buenos Aires (BA, CF)");
        assert_eq!(l[2].comment, "");
    }

    #[test]
    fn countries_once_each_by_name_with_their_zones() {
        let l = parse(
            "US\t+0\tAmerica/New_York\tEastern (most areas)\nUS\t+0\tAmerica/Chicago\tCentral (most areas)\nAX\t+0\tEurope/Mariehamn\nFR\t+0\tEurope/Paris\n",
            "US\tUnited States\nAX\tÅland Islands\nFR\tFrance\n",
        );
        assert_eq!(
            countries(&l),
            [("AX", "Åland Islands"), ("FR", "France"), ("US", "United States")]
        );
        let us: Vec<_> = of_country(&l, "US").iter().map(|z| z.city()).collect();
        assert_eq!(us, ["Chicago", "New York"]);
        assert_eq!(countries_for_language("fr-CA")[0], "FR");
        assert_eq!(countries_for_language("pt-BR")[0], "BR");
        assert!(countries_for_language("xx").is_empty());
    }

    #[test]
    fn the_link_follows_the_choice() {
        let d = std::env::temp_dir().join(format!("matte-zones-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Europe")).unwrap();
        std::fs::write(d.join("Europe/Paris"), "TZif").unwrap();
        let at = d.join("localtime");
        link(&d, &at, None).unwrap();
        assert!(!at.exists());
        for _ in 0..2 {
            link(&d, &at, Some("Europe/Paris")).unwrap();
            assert_eq!(std::fs::read_link(&at).unwrap(), d.join("Europe/Paris"));
        }
        for unknown in ["Europe/Nowhere", "Europe", "../localtime", ""] {
            link(&d, &at, Some("Europe/Paris")).unwrap();
            link(&d, &at, Some(unknown)).unwrap();
            assert!(std::fs::read_link(&at).is_err(), "{unknown}: UTC");
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
