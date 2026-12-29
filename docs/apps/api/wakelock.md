# Wakelocks

While nobody presses a key, the screen saver comes, then the box sleeps
([decision 0069](../../decisions/0069-screen-saver.md)). A video holds both
off by itself, and sound holds off sleep. For anything else worth staying
on screen, a sandboxed app takes a **wakelock** ([decision
0071](../../decisions/0071-wakelocks.md)): a music app showing what plays, a
recipe, a slideshow.

Name `"wakelock": 1` in the manifest's `min_api`, then:

```rust
use matte_sdk::WakelockKind;

// The music starts.
let lock = app.wakelock(WakelockKind::Screen)?;

// It pauses or ends.
drop(lock);
```

| Kind | Screen saver | Sleep |
|---|---|---|
| `Screen` | held off | held off |
| `System` | comes | held off |

- Hold it only while it is needed: let go when the music pauses. Both waits
  then start again.
- It counts while the app is on screen. Under the player, the keyboard or
  another app it waits, and counts again when the app is back.
- It goes with the app: one that quits or crashes leaves none behind.
- What the viewer asks for comes all the same: Sleep, the sleep timer, the
  screen saver from Quick settings, the TV turned off. A wakelock doesn't
  wake a box that sleeps. Taken while the screen saver is on because its
  time came, a `Screen` one takes it away.
- A still picture marks an OLED panel, and the screen saver isn't there to
  save it: move what you show from time to time.

Without the SDK, call `Acquire` on `/run/matte/wakelock.sock` and keep the
connection open ([the interface](README.md#devmattetvwakelockv1)).
