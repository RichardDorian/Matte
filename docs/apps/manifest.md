# The manifest

The manifest is what an app says of itself, and all the system knows of it
before running it: who it is, how to start it, whether it has a tile, what
it accepts and what it may use. The system shows and allows nothing the
manifest doesn't declare.

There are two forms, one per [kind of app](README.md):

- **Sandboxed apps**: a JSON document, published and signed with the app
  ([Publishing](oci-publishing.md), [JSON Schema](oci-manifest.schema.json)).
- **System apps**: `app.toml`, in the app's folder in the image.

Unknown keys are refused in both: a typo doesn't go unnoticed.

## Who it is

`id`, `name`, `version` and `color` are every app's, with a tile or not:
the system uses them in Settings, in notifications and while the app
starts. `translations` gives the name in other languages.

## The tile: the `launch` intent

**An app has no tile on Home unless it asks for one**, by accepting the `launch`
[intent](intents.md). With it, the app has a tile on Home and in
the Apps tab, which opens it at its start screen.

Leave it out when the app has no start screen worth opening. The system's
CD/DVD/Blu-ray app has none: a disc going in opens it, or Files. An app
that doesn't accept `launch`:

- has no tile on Home or in the Apps tab, not even while it installs, and
  no Open button in the App Store;
- is listed in Settings › System › Apps, and uninstalled there or from the
  store that installed it;
- can still accept other intents, which open it, and publish
  [rows for Home](api/content.md).

It doesn't run in the background: nothing does yet ([an app's
life](lifecycle.md)).

## Its pictures

Two, for two places:

| Picture | | Shape | Where it shows |
|---|---|---|---|
| Icon | always required | square | Settings, and beside the app's notifications |
| Banner | required with `launch` | 16:9 | its tile, on Home and in the Apps tab |

A system app names them in its `app.toml`. A sandboxed app's aren't in its
manifest: they are published beside it ([Publishing](oci-publishing.md#3-push-with-oras)).

## What it accepts: `intents`

The [intents](intents.md) that open it, one entry per type.

## What it may use

A sandboxed app lists its `permissions` and the APIs it needs (`min_api`):
see [Permissions](permissions.md). A system app has every API; it says with
`provides` what the system may ask of it.

## A sandboxed app's manifest

```json
{
  "schemaVersion": 2,
  "id": "org.example.player",
  "version": "1.4.2",
  "name": "Example Player",
  "entrypoint": ["/app/bin/player"],
  "arch": "x86_64",
  "min_api": { "ui": 1, "lifecycle": 1 },
  "permissions": ["network"],
  "limits": { "memory_mib": 256, "pids": 64 },
  "color": "#6A4BC4",
  "mono": "Ex",
  "intents": [
    { "type": "launch" },
    { "type": "uri", "patterns": ["example"] }
  ],
  "translations": { "fr": { "name": "Lecteur d'exemple" } }
}
```

| Key | | |
|---|---|---|
| `schemaVersion` | required | `2`. |
| `id` | required | Unique: a lowercase reverse domain name, 3 to 128 characters. |
| `version` | required | `MAJOR.MINOR.PATCH`, numbers only: updates compare them. |
| `name` | required | 1 to 64 characters. |
| `entrypoint` | required | The program's absolute path in the payload, then its arguments. |
| `env` | | Environment variables; never `MATTE_*`, `LD_*`, `PATH` or `HOME`. |
| `arch` | required | `x86_64` or `aarch64`. |
| `min_api` | required | The lowest version of each API it needs. A box that doesn't serve one refuses the install. |
| `permissions` | | What it may use beyond its own folders. |
| `limits` | required | `memory_mib` (16 to 2048) and `pids` (8 to 1024). |
| `color` | | Its colour, `#RRGGBB`. |
| `mono` | | Two letters on its colour, if the banner can't be shown. |
| `intents` | | The [intents](intents.md) it accepts, `launch` for a tile. |
| `translations` | | Its name by language (BCP 47 tag). |

### Version 1

Apps published with `schemaVersion` 1 still install and run. In version 1
every app has a tile, no app has an icon, and `handles` lists the patterns of a `uri` intent.
To move to version 2: turn `handles` into `intents`, with a `launch` one for
the tile, and publish an icon and a banner. An app built with an SDK from before intents must also be
rebuilt, whatever its manifest: it can't read how it was opened, and closes. A box older than version 2 refuses it, so move once your
users' boxes are updated.

## A system app's manifest: app.toml

The shell reads it when it starts; one that can't be read is listed in
Settings › System › Apps with why.

```toml
id = "matte.hello"
name = "Hello"
version = "0.1.0"
exec = "matte-hello"
args = []
color = "#6A4BC4"
mono = "He"
banner = "banner.png"
icon = "icon.png"
provides = ["live-tv"]

[[intents]]
type = "launch"

[[intents]]
type = "uri"
patterns = ["hello", "https://example.com/watch"]

[translations.fr]
name = "Bonjour"
```

| Key | | |
|---|---|---|
| `id` | required | Unique on the system: lowercase letters, digits, dots and dashes. An id another app has already is refused. |
| `name` | required | On the tile and in Settings. |
| `version` | required | Shown in Settings. |
| `exec` | required | The program's name, without a path: next to the shell (`/usr/bin`) or in `PATH`. |
| `args` | | Its arguments. |
| `color` | required | `#RRGGBB`: behind its cards on Home and on its launch screen. |
| `icon` | required | A square picture in the app's folder, beside its [notifications](api/notifications.md) and in Settings. 512x512 is plenty. Not the tile: that is `banner`. |
| `banner` | with `launch` | A 16:9 picture in the app's folder (PNG, JPEG, WebP), filling its tile and shown while it starts. 1280x720 is sharp on a 4K screen. |
| `mono` | | Two letters on its colour, if the banner can't be shown; the name's first two by default. |
| `intents` | | The [intents](intents.md) it accepts, `launch` for a tile on Home and in the Apps tab. |
| `provides` | | What it offers the system: `"live-tv"`, live channels and their guide ([Live TV](api/live-tv.md)). |
| `translations` | | Its name by language (BCP 47 tag). The viewer's language is used, else its base language (`pt-BR`, then `pt`), else `name`. |

The system makes each picture at the size it is drawn at, cut in the middle
if its shape differs. An `icon` naming one of the design system's icons
(`icon = "film"`) is refused: it must be a picture.

The program starts in the app's folder, with `MATTE_APP_ID` set. Its own
data goes in `app.data_dir()` (`/data/app-data/<id>`), made for it.

## Where Home shows it

`policy/apps.toml`'s `order` lists the apps shown first; the others follow
by name. The viewer can move a tile along Home's row or take it off Home by
holding OK on it; a newly installed app goes first in the row ([decision
0023](../decisions/0023-home-apps-arranged.md)). The Apps tab always lists
every app that accepts `launch`.
