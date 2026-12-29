# 0069: The screen saver, then sleep

**Decision.** When nobody uses the box, two things happen, one after the
other:

1. After *x* minutes (Settings > General > Power & TV > Screen saver; 10 by
   default), the screen saver: the time and the date on black, and what
   music plays.
2. *y* minutes later (Sleep, the row below; 20 by default), the box sleeps
   as with Power > Sleep.

Either can be Never. Without a screen saver, *y* counts from the last use.

Before, the setting called Screen saver turned the screen off, and nothing
put the TV to sleep: it stayed on, saying "no signal".

**Now.** Quick settings have a tile for it, Screen saver, under Audio
output: it comes at once, whatever the setting, and *y* counts from then. A
video pauses, as nobody would see it; music goes on.

**What counts as use.** A key from any remote, keyboard or controller, the
TV switching to us, a disc put in, a question from the debug bridge. And
what plays:

| | Screen saver | Sleep |
|---|---|---|
| Video plays, or live TV is paused (0034) | waits | waits |
| Music, or an app's own sound (0041) | comes | waits |
| An app on screen holds a `screen` wakelock (0071) | waits | waits |
| An app on screen holds a `system` wakelock | comes | waits |
| Paused, or nothing | comes | comes |

Both waits start again when what plays ends, not at the last key: the end
of a two-hour film mustn't turn everything off at once.

**The first key** only takes the screen saver away, as it only wakes a
sleeping box: nobody means to open what they can't see. Keys that mean the
same on every screen (Power, volume, Play, Pause, Stop, Next, Previous) act
as well.

**The TV.** Going to sleep on its own, the box sends the TV to standby only
while it shows our input, as cecd knows it (`StandbyIfShown`): someone may
be playing on a console on another input. If the TV never said which input
it shows, it is left alone. Power > Sleep and the sleep timer (0049), which
the viewer asked for, always turn it off.

**What it looks like.** Black, so an OLED panel is mostly off, with grey
text. The text glides to another place every minute, all over the screen in
turn, so nothing marks the panel; between two minutes nothing is drawn, and
the box stays idle (0020). With Reduce motion it jumps.

**Behind it**, apps are told they aren't seen (`Visible`), and Home's
featured titles and live previews stop, as while asleep. Toasts don't show;
those kept in the notifications are there afterwards.

**Not done.** Photos or an app's own screen saver.
