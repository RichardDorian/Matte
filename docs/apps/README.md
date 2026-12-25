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

## Concepts

Read these first; they hold for both kinds of app.

| Page | What it explains |
|---|---|
| [The manifest](manifest.md) | What an app declares: who it is, its tile and pictures, what it accepts and may use |
| [Intents](intents.md) | How apps are opened, and open things in other apps |
| [An app's life](lifecycle.md) | From opening to stopping, and why nothing runs in the background |
| [Permissions and the sandbox](permissions.md) | What a sandboxed app reaches, and how it asks for more |

## Guides

| Page | For | What it covers |
|---|---|---|
| [Quickstart](sdk-quickstart.md) | sandboxed | `matte-sdk`: a surface, frames, events |
| [Publishing](oci-publishing.md) | sandboxed | The payload, `oras push`, `cosign sign`, the repository's keys |
| [The repository](repository.md) | sandboxed | `matte-repo.toml`: the catalog the App Store installs from |
| [Building a system app](building.md) | system | The crate, `build.rs`, `main.rs`, adding it to the image |
| [UI and input](ui-and-input.md) | system | `start`, `run`, events, actions, focus, the design system, text entry |
| [Testing](testing.md) | system | Headless runs and screenshots |
| [Translating an app](translating.md) | both | The viewer's language, the name in other languages |

[examples/hello-sandboxed](../../examples/hello-sandboxed) is a sandboxed
app that draws its UI with [Slint](https://slint.dev) and the system's
design system.

## API specifications

[api/](api/README.md) has every API call by call: the Varlink interfaces of
sandboxed apps (defined in [`api/`](../../api)), and the `matte-app` crate
(`src/lib/app`) of system apps. The manifest's is its
[JSON Schema](oci-manifest.schema.json).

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
