# 0066: The box speaks the viewer's language

**Problem.** Every label was English. A box set up by someone who reads
another language was a box they couldn't use (ADR 0045 left the language
out of setup for that reason: there were no translations).

## Decision

- **One language per box**, `language` in settings.toml, a BCP 47 tag
  (`fr`, `pt-BR`); none is English, the language the text is written in.
  A tag with no catalogue is shown in its base language (`pt-BR` → `pt`),
  else in English. Chosen in Settings > General > Language & region and as setup's
  first step; applied without a reboot.
- **gettext catalogues, built in.** One per language for the whole system,
  `po/<tag>.po`, from one template, `po/matte.pot`. Nothing is read from
  the disk at run time, and the image gains no library.
- **Slint and Rust share the catalogue.** Slint's `@tr` with bundled
  translations: `matte-app-build` lays the catalogues out under each
  crate's name, and Slint keeps only the strings that crate's `.slint`
  files use. Rust text uses `matte-i18n`'s `tr!`/`trn!`, the same syntax
  and placeholders, the same entries (no default context: a text is one
  entry wherever it is shown).
- **Who selects it.** The shell, when its window exists and when the file
  changes; apps through the SDK (`Preferences.language`); sandboxed apps
  with `dev.mattetv.ui.v1.GetLanguage` (then `language` events, only to an
  app that asked) and `MATTE_LANGUAGE`/`LANGUAGE` in their container.
  Daemons whose replies the viewer reads (netd, btd, devd, cecd, the
  player) follow settings.toml with `matte_settings::follow_language`.
- **Whole sentences.** A sentence is one string; counts are plurals
  (`trn!`) with each language's rule. Technical reasons (ADR 0062), D-Bus
  and protocol names, and the log stay English.
- **An app's own name** in other languages: `[translations.<tag>] name` in
  app.toml and the OCI manifest, `[apps.translations.<tag>]` in a
  repository's listing (name, summary, description).
- **Shipped first:** French and German, complete. A language ships when
  the shell, Settings, setup and the first-party apps are translated; an
  app's missing strings fall back to English.

## How

`tools/i18n.py extract` (`just i18n`) reads `tr!`, `trn!`, `tr_noop!` and
`@tr` into the template and merges it into every catalogue; `just test`
fails when one is out of date. `en-XA`, a pseudo-language (development
builds offer it), accents every letter and lengthens the text by a third:
a render in it shows text that isn't marked and labels too long for their
place. `MATTE_LANGUAGE` renders headless in a language
(`just screenshots fr`). Translating an app: docs/apps/translating.md.
The plan this came from, with its steps: docs/i18n-plan.md.

## Not done here

Right-to-left scripts (layout mirroring, fonts, bidi subtitles); Indic and
Thai scripts; defaulting to the TV's menu language over CEC in setup
(cecd doesn't ask for it yet); time zone and country names (from
tzdata, in English); audio and subtitle tracks preferred in the box's
language.
