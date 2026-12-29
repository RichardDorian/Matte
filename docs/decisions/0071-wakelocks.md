# 0071: Wakelocks

**Decision.** An app on screen can hold off the screen saver and sleep
(decision 0069) with a **wakelock**, through a system API of its own,
`dev.mattetv.wakelock.v1` (`min_api` names `"wakelock"`):

- `screen`: neither the screen saver nor sleep comes, as for a video;
- `system`: the screen saver comes, sleep doesn't, as for music.

**Why.** The shell knows what it plays, not why an app is on screen. Encore
(0041) shows the cover and what comes next while music plays, and the
screen saver covered it after ten minutes. Sound alone can't decide: for
another app, the screen saver over music is right. The app knows.

**The connection is the wakelock.** `Acquire` holds one until `Release` or
until the connection closes, so an app that crashes leaves nothing behind
and there is no number to keep or time-out to renew. The SDK gives a value
that lets go when dropped.

**Only on screen.** A wakelock counts while its app is on screen. Under the
player, the keyboard or another app it waits: what covers it decides. Apps
don't run in the background (0022), so none keeps the box awake from there.

**The viewer wins.** Power > Sleep, the sleep timer (0049), the TV turned
off (0058) and the screen saver from Quick settings come all the same. Over
a `screen` wakelock, an asked-for screen saver is followed by sleep after
its usual wait; the next key brings the app and its wakelock back.

**No permission.** An app can already keep the box awake by playing a
silent video, and the viewer can always put it to sleep, so it isn't in the
list the App Store shows. The shell's log says who holds one.

**Not done.** Wakelocks for system apps (none needs one), and showing in
Settings which app holds one. A box whose TV shows another input stays
awake with a wakelock.
