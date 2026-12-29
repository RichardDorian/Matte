# An app's life

1. **An [intent](intents.md) opens it**: `launch`, from its tile, or
   another it accepts. The system starts its program. Its
   tile shows until its first frame.
2. **`Open`** brings the intent: do what it says, the start screen for
   `launch`. It comes again if another intent arrives while the app
   runs.
3. **It draws.** A sandboxed app calls `ready()` once its first frame is
   committed: an update that never does is rolled back.
4. **It gets the remote's actions** while it is on screen, and
   `Visible(false)` while the player, the system keyboard or the screen
   saver covers it, or the box sleeps.
5. **It stops** when the viewer leaves: Back on its first screen (the app
   asks to close), or Home, which stops every app. It gets `Stop`, saves,
   and has a second to exit (`stop_timeout_ms` in `policy/apps.toml`)
   before it is killed.

An app stays open under what it opens: another app, the player, the
keyboard. Coming back finds it as it was. Coming back after Home is a new
start.

While nobody presses a key, the screen saver comes over the app, then the
box sleeps, unless the app plays a video or holds a
[wakelock](api/wakelock.md).

## Nothing runs in the background

An app runs only while it is open, so a TV box's memory is for the video
([decision 0022](../decisions/0022-apps.md)). What Home should show in the
meantime, the app [publishes](api/content.md) and the system keeps; music
goes on in the system's [music player](api/music.md). The one exception is
a [channel provider](api/live-tv.md), started without a screen while the
system waits for its answer.

An app without a [tile](manifest.md#the-tile-the-launch-intent) is no
different: having no tile doesn't let it run on its own.

## The calls

- Sandboxed: [`dev.mattetv.lifecycle.v1`](api/README.md#devmattetvlifecyclev1),
  `App::events`, `ready`, `request_quit` in `matte-sdk`.
- System: `matte_app::start`, `on_event`, `run`, `close`
  ([UI and input](ui-and-input.md)).
