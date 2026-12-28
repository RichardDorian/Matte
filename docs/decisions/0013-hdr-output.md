# 0013: HDR video switches the TV to HDR

**Decision.** With HDR set to Auto, HDR video (HDR10 / PQ, HDR10+, HLG)
switches the TV to that signal for as long as it plays, and the picture
is sent as it is: no tone mapping. Menus stay SDR; leaving the video
switches back at once. The TV must declare the transfer in its EDID, and
the GPU driver must offer `HDR_OUTPUT_METADATA`, `Colorspace` and a
`max bpc` of at least 10 on the output; otherwise, or with HDR Off, the
video is tone-mapped into SDR (decision 0012) and Settings says why Auto
can't work.

**The switch** (`KmsDisplay::set_hdr`, legacy property sets, each one a
commit the kernel may turn into a mode set):

- `max bpc` 10, `Colorspace` BT2020_RGB;
- `HDR_OUTPUT_METADATA`: a static metadata type 1 infoframe (CTA-861-G)
  with the EOTF (ST 2084 or HLG) and the content's mastering display
  (ST 2086) and light levels (MaxCLL, MaxFALL), from the container or,
  when it has none and the input is seekable, from the first frame's SEI
  (the player decodes it at open, then rewinds). On a pipe, reading ahead
  would lose packets. Missing values are sent as zeros (unknown);
- new scanout buffers in XRGB2101010.

Going back restores `max bpc`, `Colorspace` Default, no metadata, and
XRGB8888 buffers.

**One switch.** When a video needs both another refresh rate (decision
0004) and HDR, both go to the display in one atomic commit (the mode, `max
bpc`, `Colorspace`, the HDR metadata and the new 10-bit buffers), so the TV
resyncs once. Done one after the other, they were two modesets a second
apart, and the TV went black twice. Without the atomic API, or if the
driver refuses the commit, they are still done one after the other. There
is no waiting for the TV afterwards: HDMI says nothing about when it shows
a picture again, and a fixed pause would only guess.

**The picture.** The shell tells the player the signal with the screen
size (`PlayerCommand::Output { signal }`); the player makes a new frame
ring and sends frames in that transfer as 10-bit BT.2020 RGB (swscale
straight to XRGB2101010, full chroma interpolation for exact values),
subtitles converted into the signal. The UI over the
video (controls, toasts, panels) is SDR: it is converted as it is blended,
BT.709 to BT.2020 with SDR white at HDR reference white (BT.2408: 203
nits in PQ, 75% in HLG), as a TV shows SDR in HDR mode.

**Cost.** On a display plane (decision 0017), nothing: the frame goes up
as decoded. Converted by the CPU instead (subtitles shown, or no plane), a
4K HEVC Main 10 frame decoded by the GPU (i915, Tiger Lake, 8 cores)
takes about 20 ms to reach the ring: 9 ms
mapping the VA surface, 4 ms copying it out with streaming loads (GPU
memory is mapped uncached), 7 ms in swscale. That fits 24 fps with
little room; a slower CPU can't keep up. Frames already late are then
skipped before conversion (counted in the information panel), so the
decode thread keeps reading sound and passthrough never starves.

**HDR10+.** HDR10+ video is PQ video whose frames carry dynamic
metadata (SMPTE ST 2094-40, in the HEVC SEI): the player detects it at
open (the stream's coded side data, or the first frame's SEI when the
container's mastering metadata would otherwise skip the probe) and each
frame's metadata travels with it in the frame ring, as its ITU-T T.35
payload. The signal is HDR10+ when the TV declares HDR10+ in its EDID
(the HDR10+ vendor block) *and* the driver can send dynamic metadata:
the connector property `HDR_DYNAMIC_METADATA`, a blob holding the
frame's T.35 payload, which the driver turns into the infoframe the TV
takes (the HDR10+ VSIF, or CTA-861's Dynamic HDR Extended InfoFrame).
The static infoframe above still carries the PQ signal itself. The
shell hands the display each shown frame's payload when it changes
(metadata changes by scene, not by frame): in the frame's own atomic
commit where one shows it, just before its flip otherwise. A driver
that refuses a payload is logged and that payload given up, so the
picture never wedges on its metadata; switching the signal clears it.

Stock i915 and amdgpu offer no `HDR_DYNAMIC_METADATA` (DRM has no
dynamic-metadata property yet: `HDR_OUTPUT_METADATA` is static type 1
only), so on them HDR10+ video gets its HDR10 signal (the PQ picture
as it is, no tone mapping), and the information panel and Settings say
why the TV stays in HDR10. Sending the metadata needs a kernel driver
that offers the property; that is kernel work, the remaining half of
issue #70.

**Not done.** Dolby Vision (its HDR10 base layer plays, as HDR10). HLG
video on a TV that accepts only HDR10 is tone-mapped rather than converted
to PQ. The whole path is on the CPU; the plane path (decision 0003) will
put frames on a KMS plane instead.

**Since.** [Decision 0044](0044-rendering.md): where the GPU draws the UI,
it also makes the 10-bit HDR frame (video in the signal as it is, the UI
converted by a shader) and the UI plane's buffer above video; the CPU
conversion stays for the software renderer.
