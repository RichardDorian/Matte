# Writing apps for Matte

There are two kinds of app:

- **Sandboxed apps**: every app the viewer installs, such as
  [Jellyfin](https://github.com/DimMarr/matte-jellyfin). A signed OCI
  artifact, run in a container, that reaches the system only through
  Varlink APIs. **To write an app for Matte, write one of these.**
- **System apps**: Files, Settings, the App Store, CD/DVD/Blu-ray and IPTV,
  in `src/apps/`, part of the system image ([decision
  0022](../decisions/0022-apps.md)). They run outside the sandbox, on the
  `matte-app` crate. Nothing outside the image can be one.

Both draw their own UI; the shell shows it full screen, gives it the
remote's actions and keeps the volume, Quick settings and the toasts
over it. The App Store lists the apps of [repositories](repository.md)
([decision 0028](../decisions/0028-app-store-repositories.md)), and the
system installs them ([decision 0060](../decisions/0060-installing-apps.md)).

## Sandboxed apps (OCI, decisions 0035 to 0039)

| Page | What it covers |
|---|---|
| [Quickstart](sdk-quickstart.md) | `matte-sdk`: a surface, frames, events |
| [System APIs](api/README.md) | `dev.mattetv.lifecycle.v1`, `ui.v1`, `storage.v1`, `player.v1`, `content.v1`, `notify.v1`, `audio.v1` |
| [Publishing](oci-publishing.md) | The manifest, the payload, `oras push`, `cosign sign`, the repository's keys |
| [Manifest schema](oci-manifest.schema.json) | JSON Schema of the app manifest |
| [The repository](repository.md) | `matte-repo.toml`: the catalog the App Store installs from |
| [Translating an app](translating.md) | The viewer's language, the name in other languages |

[examples/hello-sandboxed](../../examples/hello-sandboxed) draws its UI
with [Slint](https://slint.dev) and the system's design system.

## System apps (matte-app)

The API is the `matte-app` crate (`src/lib/app`) and the build helper
`matte-app-build` (`src/lib/app-build`).

| Page | What it covers |
|---|---|
| [Building a system app](building.md) | The crate, `build.rs`, `main.rs`, adding it to the image |
| [The manifest](manifest.md) | `app.toml`: id, name, program, tile, URIs |
| [UI and input](ui-and-input.md) | `start`, `run`, events, actions, focus, the design system, text entry |
| [Translating an app](translating.md) | `@tr`, `tr!`, the viewer's language, the name in other languages |
| [Video player](api/player.md) | `play`, `PlaybackProgress`, `PlaybackEnded`, resuming, servers |
| [Music player](api/music.md) | `play_music`, its queue, `MusicEvent` |
| [Sound](api/audio.md) | `audio_start`: sound the app makes itself, played while it stays on screen |
| [Content for Home](api/content.md) | `publish`: featured titles, Continue watching, rows |
| [Live TV](api/live-tv.md) | Channel providers: `publish_lineup`, `publish_guide`, resolving a channel when it is tuned to |
| [URIs](uri.md) | Opening links, and the links an app opens |
| [Storing data](api/storage.md) | `local_storage`, `cache_storage`: what the app keeps, what the system may empty |
| [Notifications](api/notifications.md) | `flash`, `notify` |
| [System API](api/system.md) | What only system apps may ask |
| [Testing](testing.md) | Headless runs and screenshots |
| [Protocol](api/protocol.md) | The messages under the API |

## The life of a system app

1. The viewer opens it: its tile on Home or in the Apps tab, or a link it opens
   (a card on Home, another app).
2. The shell starts its program with a socket (fd 3) and a surface
   (fd 4). `matte_app::start()` connects to them.
3. The app gets `Event::Open(None)` (its start screen) or
   `Event::Open(Some(uri))`, and draws. Its tile shows until its first
   frame.
4. It gets actions while it is on screen; `Visible(false)` while the
   player or the system keyboard covers it.
5. Back on its first screen: it calls `app.close()`. Or the viewer presses
   Home. Either way it gets `Event::Stop`, `run()` returns, and it has a
   second (`stop_timeout_ms` in `policy/apps.toml`) to exit before it is
   killed.

Nothing runs in the background. What the app wants Home to show while it
isn't running, it publishes ([content](api/content.md)); the shell keeps it.

## Rules

- Draw everything at 1920x1080 in Slint's logical pixels; the shell sets
  the scale for 4K. Use the design system's tokens (`Theme`) and
  components, so the app looks and moves like the system.
- Never block the UI thread: work goes on threads, results come back with
  `slint::invoke_from_event_loop`.
- Back always goes back, and on the first screen it closes the app.
- Keep what must survive in `app.local_storage()`, and what can be
  fetched again in `app.cache_storage()`, which the system empties when it
  needs the room ([storing data](api/storage.md)). Both are the app's alone.
