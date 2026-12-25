# The manifest: app.toml

Every [system app](README.md) is a folder with an `app.toml` (a sandboxed
app's manifest is [another](oci-publishing.md)). The shell reads it when it
starts; one that can't be read is listed in Settings > System > Apps with why.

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
handles = ["hello", "https://example.com/watch"]
provides = ["live-tv"]
```

| Key | | |
|---|---|---|
| `id` | required | Unique on the system: lowercase letters, digits, dots and dashes, reverse domain style. An id another app has already is refused. |
| `name` | required | On the tile and in Settings > System > Apps. |
| `version` | required | Shown in Settings > System > Apps. |
| `exec` | required | The program's name, without a path: next to the shell (`/usr/bin`) or in `PATH`. |
| `args` | | Its arguments. |
| `color` | required | The app's colour, `#RRGGBB`: behind its cards on Home and on its launch screen. |
| `banner` | required | Its banner: a 16:9 picture in the app's folder (PNG, JPEG, WebP) filling its tile on Home, in the Apps tab and in the App Store. 1280x720 shows sharp on a 4K screen. |
| `icon` | required | Its icon: a square picture in the app's folder, beside its [toasts and notifications](api/notifications.md) and in Settings > System > Apps. 512x512 is plenty. |
| `mono` | | Two letters on its colour, on the tile, if the banner can't be shown; the name's first two by default. |
| `handles` | | The [URIs](uri.md) it opens. |
| `provides` | | What it offers the system: `"live-tv"`, live channels and their guide for Home's Live tab ([Live TV](api/live-tv.md)). |
| `translations` | | Its name in other languages, by BCP 47 tag: `[translations.fr]` then `name = "Bonjour"`. The viewer's language is used, else its base language (`pt-BR`, then `pt`), else `name`. |

Unknown keys are refused: a typo doesn't go unnoticed. The system makes
each picture at the size it is drawn at, so any size works; it fills its
place, cut in the middle if its shape differs.

An `icon` naming one of the design system's icons (`icon = "film"`) is
refused: it must be a picture.

The program starts in the app's folder (its working directory), with
`MATTE_APP_ID` set. Its own data goes in `app.data_dir()`
(`/data/app-data/<id>`), made for it.

## Where Home shows it

`policy/apps.toml`'s `order` lists the apps shown first, in that order;
the others follow by name. The viewer can then move an app along Home's
row or take it off Home by holding OK on its tile; a new app goes at the
end of the row ([decision 0023](../decisions/0023-home-apps-arranged.md)).
The Apps tab always lists every app.
