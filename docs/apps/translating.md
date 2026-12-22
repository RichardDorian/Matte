# Translating an app

The viewer chooses the box's language in Settings > General > Language & region (and
in setup). An app shows its text in it if it can.

## A native app (matte-app)

Mark the text the viewer reads. In Slint, `@tr`:

```slint
Text { text: @tr("Play"); }
Text { text: @tr("{n} episode" | "{n} episodes" % count); }
```

In Rust, `tr!` and `trn!` from `matte_app` (the same syntax, and the same
placeholders: `{}` in order, `{0}` by position, `{n}` the count):

```rust
use matte_app::{tr, trn};
let title = tr!("Couldn't open {}", name);
let count = trn!("{n} episode" | "{n} episodes" % episodes.len());
let menu = tr!("Menu" => "Open"); // a context, where one word means two things
```

Write whole sentences: a translation may order the words differently, so
never glue a sentence from pieces.

The language is selected before the app's window is drawn and again when
the viewer changes it; text the app made in Rust (a model it filled) it
makes again on `Event::Preferences`.

Translations are gettext catalogues, `po/<tag>.po` (`fr.po`, `pt-BR.po`),
built into the app. For an app in its own repository, point both halves at
its own folder in `.cargo/config.toml`:

```toml
[env]
MATTE_PO_DIR = { value = "po", relative = true }
```

The first-party apps use the system's catalogues in this repository's
`po/`, made with `tools/i18n.py` (`just i18n` extracts the marked text,
`tools/i18n.py new de` starts a language, `stats` says how much is done).
`MATTE_LANGUAGE=fr` renders an app in a language headless; `en-XA`, a
made-up language with every letter accented and a third longer, shows text
that isn't marked and labels too long for their place.

## A sandboxed app (matte-sdk)

`App::language()` (`dev.mattetv.ui.v1.GetLanguage`) gives the language as a
BCP 47 tag (`en`, `fr`, `pt-BR`); from then on `Event::Language` says when
it changes. The container also starts with it as `MATTE_LANGUAGE`, and as
`LANGUAGE` (`pt_BR`) for gettext. Use any translation library: the SDK
doesn't choose one.

## The app's name

The manifest gives the name in other languages, shown on Home, in Settings
and in the App Store:

```toml
name = "Hello"

[translations.fr]
name = "Bonjour"
```

In an OCI manifest it is `"translations": { "fr": { "name": "Bonjour" } }`;
a repository's listing translates `name`, `summary` and `description`
under `[apps.translations.fr]` ([Repositories](repository.md)). The
viewer's language is used, else its base language, else the name as
written.
