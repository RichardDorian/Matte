# 0068: Intents open apps, and a tile is one of them

**Decision.** Apps are opened by *intents*: typed requests, which an app
accepts by declaring them in its manifest. There are two types:

- **`launch`**: show the start screen. The viewer picked the app's tile,
  which an app has, on Home and in the Apps tab, only if it accepts
  `launch`. By default it has none.
- **`uri`**: show what a URI names, the links apps opened before (decision
  0022). The system gives it to an app that accepts that URI.

What an app declares and how is in [docs/apps](../apps/README.md).

**Why.** Being installed and having something to show from Home are not
the same. The CD/DVD/Blu-ray app is useless without a disc, and an app that
only answers others would show a dead tile. As for opening apps, links were
a case of their own; the next reason to open one (share this, search for
that) would have been another. A type on the request leaves room for it.

## The tile and the pictures

- Without `launch`, an app has no tile (nor while it installs) and no Open in
  the App Store. Settings lists every app, and uninstalls it.
- What it publishes for Home shows after the rows of the apps on Home.
- **Every app has an icon**, a square picture: Settings and notifications
  show it, tile or not. **A banner**, 16:9, is the tile: it is required
  with `launch` only. The rule is the same for system apps (`app.toml`) and
  installed ones, whose pictures are layers of the artifact (decision
  0035). An install without them is refused, and so is an icon that isn't
  square: cut to fit, it would lose its sides.

## Intents

- **The tile has no key of its own.** A `launcher` flag beside the intents
  would say the same thing twice, and could contradict them.
- **Only the system sends `launch`**, to the app whose tile was picked. It
  says nothing of which app to open, and an app that could name one would
  open any other. System apps have `OpenApp` for that.
- **The sender of a `uri` names no app** and gets no result. Without an app for an
  intent, the viewer is told.
- **One way in.** Home's cards, apps and the shell itself all send them
  through the shell's one resolver. The choice between several apps is as
  before: `policy/apps.toml` (`[intents.uri]` now), the most specific
  pattern, a system app, the first id.
- **`tv://` stays the shell's**, which draws Live TV. `provides` stays
  apart too: it is a role the system calls on, not a request to open.
- **An unknown type is refused** when the manifest is read.

## Discs

The CD/DVD/Blu-ray app doesn't accept `launch`. It accepts `disc:` URIs, which name
a disc by where it is mounted, or an audio CD by its drive. They come from:

- **Files**, which shows "Play the disc" above the files of a disc or of a
  copy of one, and alone for an audio CD;
- **a disc going in**, when Home's own tab is in front with nothing open or
  playing. Otherwise the viewer is only told: a disc never takes the
  screen from something else.

devd says which volumes play as discs (`Volume::disc`), once, as it mounts
them. A disc of plain files only gets the toast.

## Compatibility

- **OCI manifests** go to `schemaVersion` 2. Version 1 is still read, as
  what it meant: a tile, no icon, and `handles` as the patterns of a `uri` intent.
  Published apps are signed and can't be changed by the box; without this
  their tiles would go. A box older than this refuses version 2, and says
  so.
- **`dev.mattetv.lifecycle.v1`** changes in place: `open` carries an
  `intent`, always, instead of a `uri`, and `SendIntent` replaces `OpenUrl`. There
  is no v2: Matte is experimental, and serving two versions isn't worth it
  yet. An app built before must be rebuilt with the current SDK: it can't
  read how it was opened, and closes.
- **`app.toml` and the system apps' protocol** (now 2) change at once: they
  ship in the same image as the shell.

## Not done

- **Running in the background.** An app without a tile can be installed,
  but nothing starts it unless an intent does (decision 0022). A backup app
  needs a decision of its own on when it runs and what it may take.
- **Other types of intent**, and an answer to the sender.
