# Intents

An intent is a request, "do this". **Every app is opened by one**, and
says in its [manifest](manifest.md) which it accepts. An app that wants
something from another sends an intent to **the system**, which chooses an
app that accepts it: the sender never names the app, nor learns which one
it was ([decision 0068](../decisions/0068-intents.md)).

## Types

| Type | Means | Carries | Sent by |
|---|---|---|---|
| `launch` | Show the start screen: the viewer picked the app's tile | | the system |
| `uri` | Show what this URI names | `uri` | apps and the system |

An app that accepts `launch` has a tile on Home and in the Apps tab. One
that doesn't has none, and only its other intents open it.

A `launch` goes to the app whose tile was picked. Apps can't send it: it
says nothing of which app to open.

An app that declares a type the system doesn't know is refused at install.

## Accepting intents

An app lists the types it accepts in its [manifest](manifest.md), once
each, and for `uri` the patterns of the URIs:

```toml
# app.toml, system apps
[[intents]]
type = "launch"

[[intents]]
type = "uri"
patterns = ["hello", "tmdb://movie", "https://www.example.com/watch"]
```

```json
"intents": [
  { "type": "launch" },
  { "type": "uri", "patterns": ["hello", "tmdb://movie"] }
]
```

A pattern is `scheme`, `scheme://host` or `scheme://host/path`:

| Pattern | Matches | Doesn't match |
|---|---|---|
| `tmdb` | `tmdb://movie/1003596`, `tmdb://show/1396/1/1` | `http://x` |
| `tmdb://movie` | `tmdb://movie/1003596` | `tmdb://show/1396` |
| `https://example.com/watch` | `https://example.com/watch?v=3`, `https://user@Example.com:443/watch/x` | `https://example.com/watchlist` |
| `settings` | `settings:network` | |

Scheme and host ignore case; the path matches whole segments; query and
fragment don't count.

The app gets the intent as an event, when it starts and again whenever
another comes while it runs:

```rust
Event::Open(Intent::Launch) => start_screen(),
Event::Open(Intent::Uri { uri }) => show(&uri),   // matte-app
Event::Open(Intent::Uri(uri)) => show(&uri),      // matte-sdk
```

An app already open is brought back, and whatever was opened over it
closes; for a `launch` it comes back as it was, without an event. Otherwise
it starts, and a system app draws nothing before that
first `Open` (half a second at most): its first frame is already the page
asked for, never the start screen.

What an app on screen plays itself ([video](api/player.md) or
[sound](api/audio.md) it feeds the player) goes on when an intent comes:
if the page asked for doesn't play it, the app stops it. It ends when the
intent opens another app.

Any app can send an intent, with any URI: check it as you would check what
a web page gives you.

## Sending one

```rust
app.open_uri("tmdb://movie/1003596");              // a uri intent
app.send_intent(Intent::uri("settings:network"));  // the same, written out
```

There is no result. If no app accepts it, the viewer is told and nothing
opens.

## When several apps accept a URI

1. `policy/apps.toml`, `[intents.uri]`: the most specific pattern there
   that matches names the app (if that app accepts the URI).
2. Else the app whose own matching pattern is the most specific.
3. Then a system app before a sandboxed one, then the first by id.

## The system's URIs

| URI | Opens |
|---|---|
| `file:///…` | Files: the file's folder on its drive, and plays it from where the viewer stopped. |
| `disc:///run/media/sr0`, `disc:///dev/sr0` | CD/DVD/Blu-ray, on that disc: by where it is mounted (a copy on a drive too), or an audio CD by its drive. |
| `tv://channel/<provider>/<channel>` | Live TV: plays that channel, Home's Live tab behind it. The shell answers these itself. `matte_live::uri` makes them. |
| `settings:` | Settings. `settings:network`, `display`, `sound`, `devices`, `accessibility`, `apps`, `system`, `diagnostics` open that category; `settings:setup` is the first setup, which the shell opens (decision 0045). |
| `jellyfin://item/<id>` | Jellyfin, once installed from the App Store: plays that film or episode from where it was left. |

For system apps, `matte_app::uri` has `file_uri` and `file_path`,
`disc_uri` and `disc_path` for paths with any character in them, and
`Pattern` and `Uri` to match like the shell does.
