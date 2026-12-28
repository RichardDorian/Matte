# 0070: Dolby Vision on the Raspberry Pi 5

**State.** A test, not a feature: only the Pi 5 image has what it needs.
Low latency was seen on one TV (a Xiaomi Mi TV, 2026-12-28), which showed
its Dolby Vision logo; standard on none yet.

**Decision.** With HDR and Dolby Vision both set to Auto, Dolby Vision
video goes to the TV in the way the TV's EDID says it takes it (Dolby's
vendor-specific video data block):

| | Standard ("TV-led") | Low latency |
|---|---|---|
| On the wire | 8-bit full-range RGB, which carries 12-bit 4:2:2 and the metadata | YCbCr 4:2:2 12-bit, PQ, BT.2020 |
| Who maps the picture | the TV, with the film's dynamic metadata | nobody: see below |
| Made by | `pi-dv-engine`, on the GPU (Vulkan) | the display hardware, from the decoded frame |
| TV must say | standard | low latency |

A TV that takes both gets standard. One that takes neither, or a refused
mode set, gets the base layer as before: HDR10 or HLG (decision 0013).
Settings > Picture can force either way or turn it off.

**Where it comes from.** [libreelec-rpi-dv](https://github.com/dangerouslaser/libreelec-rpi-dv)
found out how to do this on a Pi 5. From it we take the kernel patches
that add the `Dolby Vision` connector property (0002 to 0005 of the
board's patches) and the engine, GPL-2.0-or-later, as a package of its
own, unchanged. The low-latency value of the property (0006) is ours. The
player opens the engine with `dlopen` the first time it is needed: other
boards build and run without it.

**One commit.** The mode, the property, the colour format and the buffers
change in one atomic commit, both ways. Standard needs `Broadcast RGB`
Full, 8 bits, no HDR metadata, a mode as wide as the video and no scaling:
one changed bit and the TV shows a green and purple picture.

**Limits.**

- *Low latency has no dynamic metadata.* The player should apply it (the
  RPU) and fit the picture to the TV's peak before sending it. We don't:
  the TV gets the HDR10 base layer as it is, in its Dolby Vision mode.
  Highlights above the TV's peak may clip, so it may look no better than
  HDR10, or worse.
- *Nothing can be drawn over standard frames.* Subtitles are put in by the
  engine; controls and toasts over the video have wrong colours, and in the
  first rows may damage the metadata.
- *The enhancement layer isn't decoded.* A profile 7 film with a full one
  (FEL) doesn't go out as standard. One with a minimal one (MEL) does.
- *Profile 5* has no HDR10 base layer, so it can't go out as low latency.
- A frame the engine fails to make is skipped and counted with the others.
- The player waits for the GPU before it shows a frame; no fence goes to
  the kernel.
