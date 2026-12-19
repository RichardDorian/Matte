//! Filling a translated text's placeholders, the way Slint's `@tr` does:
//! `{}` takes the next argument, `{0}` the first, `{n}` the count of a
//! plural, `{{` and `}}` are braces.

use std::fmt::Display;

/// `text` with its placeholders filled from `args` (and `n`). A
/// placeholder with no argument is left as it is, so a translation that
/// names one too many shows the mistake instead of losing the text.
pub fn fill(text: &str, args: &[&dyn Display], n: Option<i64>) -> String {
    if !text.contains(['{', '}']) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut next = 0;
    let mut rest = text;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if let Some(after) = tail.strip_prefix('}') {
            out.push('}');
            rest = after;
            continue;
        }
        let Some(end) = tail.find('}') else {
            out.push_str(tail);
            return out;
        };
        let name = &tail[1..end];
        let value: Option<String> = if name.is_empty() {
            next += 1;
            args.get(next - 1).map(|a| a.to_string())
        } else if name == "n" {
            n.map(|n| n.to_string())
        } else {
            name.parse::<usize>()
                .ok()
                .and_then(|k| args.get(k))
                .map(|a| a.to_string())
        };
        match value {
            Some(v) => out.push_str(&v),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn placeholders() {
        assert_eq!(fill("plain", &[], None), "plain");
        assert_eq!(fill("{} of {}", &[&1, &"two"], None), "1 of two");
        assert_eq!(fill("{1} before {0}", &[&"a", &"b"], None), "b before a");
        assert_eq!(
            fill("{n} apps for {}", &[&"Ana"], Some(3)),
            "3 apps for Ana"
        );
        assert_eq!(fill("{{literal}} }}", &[], None), "{literal} }");
    }

    #[test]
    fn missing_arguments_stay_visible() {
        assert_eq!(fill("{} and {}", &[&"x"], None), "x and {}");
        assert_eq!(fill("{5}", &[], None), "{5}");
        assert_eq!(fill("open {", &[], None), "open {");
    }
}
