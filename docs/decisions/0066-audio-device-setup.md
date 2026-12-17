# 0066: A new audio device is set up in a few questions

**Decision.** The first time an audio output device is connected, Matte
takes a guess at what it is in the room and offers a short setup to say
for sure: headphones or speakers, how many speakers, where each one is,
and a sound on each. Every answer is also a setting of the device, on its
page in Settings > Sound (decision 0010), changed there without going
through the setup again (issue #186).

**New.** A device is new when its identity (decision 0010:
`hdmi:<EDID maker+product>:<name>`, `usb:<vid:pid>:<name>`,
`bt:<address>:<name>`, `analog:<card>:<jack>`) isn't among the devices
Matte remembers. Forgotten ("Forget this device"), it is new again the
next time.

**The guess.** Saved with the device as soon as the shell first sees it,
so a viewer who never answers still gets it, and never asked again:

- *Headphones*: Bluetooth says so (its device class), or the device's
  name or jack says headphone, headset, earphone, earbud, buds or AirPods.
  A Bluetooth speaker is a speaker whatever its name.
- *Speakers*, otherwise. On HDMI, the layout comes from the speakers the
  sink declares (its ELD's allocation): seven or more besides the
  subwoofer is 7.1, five or six is 5.1, else 2.1 with a subwoofer, 2.0
  without; height speakers aren't counted. Without an allocation, and for
  the other connections, from the channels the device takes (8: 7.1, 6:
  5.1, else 2.0).

The guess leaves Channels on Auto: it comes from what the device reports,
which Auto already follows. It is marked a guess (`confirmed` false), and
the device's page says so.

**The notification.** The shell keeps "New audio device: <name>" in Quick
settings' notifications, with **Set up** under it, and its toast says where
to find it. OK on it closes Quick settings and opens the setup in
Settings, on `settings:speakers/<device id>`; it leaves the list once
opened. During the first setup (decision 0045) there is no toast, the
notification waits. A toast can't take focus (it would steal keys from
what the viewer is doing), so the notification, not the toast, opens the
setup. Ignored or cleared, nothing more is asked: the guess stays.

**The setup.** The first setup's screen (one question per screen, decision
0045), its own steps:

| Step | Shown | What it holds |
|---|---|---|
| What is it? | always | **Speakers** or **Headphones**, the current one marked |
| How many speakers? | speakers | 2.0, 2.1, 5.1, 7.1; a layout the device takes fewer channels for says it is mixed down |
| Where are they? | speakers | Each speaker and where it is; OK chooses among a few places |
| Hear each one | speakers | OK on a speaker plays a sound on it alone |
| All set | always | **Done**: what it is now |

OK on an answer saves it and goes on; Continue keeps the one shown. Back
goes to the step before, and from the first leaves the setup, the guess
kept. Done marks the device `confirmed` and closes Settings, back to what
was on screen.

**Places.** A remote picks from a list, not a map: left of the screen,
above or below it, right of it, on your left, on your right, behind you
on the left or the right, anywhere in the room (a subwoofer). Each
speaker starts where its layout puts it, and only the ones moved are
written down. Nothing plays differently yet: the places are for what
renders sound to the room (Atmos's objects, virtual speakers) to come.

**What it changes.** Headphones get stereo PCM (Channels: Stereo). A
layout sets Channels to its own: 2.0 and 2.1 stereo (a 2.1 system feeds
its subwoofer itself), 5.1 six, 7.1 eight; a value the device doesn't take
counts as Auto, as before. Channels stays its own setting afterwards.

**The test sound.** An audio stream of the Settings app (decision 0041) of
as many channels as the layout's (6 for 2.1, for its subwoofer's channel),
silent but for the speaker's: 1.5 s of 440 Hz, 50 Hz for the subwoofer,
at -12 dBFS, faded in and out. The player sends it to the audio output,
so it can be heard only while the device is the one in use; the step
says so otherwise. Channels go in FFmpeg's default order (FL FR FC LFE,
then SL SR for 5.1, BL BR SL SR for 7.1).

**Left out.** Free placement on a room map, distances and levels per
speaker (a receiver's own setup does them), and spatial audio for
headphones (issue #187).

**Testing.** `matte-settings` tests the guess, the places' file format and
the test channels; Settings' render test goes through a receiver's setup
from `settings:speakers/…` and checks what is saved; the shell's
navigation test checks OK on a notification.
