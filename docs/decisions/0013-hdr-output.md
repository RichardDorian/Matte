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
(the HDR10+ vendor block) *and* the driver can send the metadata: the
connector property `HDR10_PLUS_INFOFRAME`, the 27 bytes of the HDR10+
vendor-specific infoframe. The static infoframe above still carries the PQ
signal itself. The shell hands the display each shown frame's metadata
when it changes (by scene, not by frame): in the frame's own atomic commit
where one shows it, just before its flip otherwise, never with a mode set.
A frame without any keeps the last one sent. An infoframe the driver
refuses is given up and logged once, so the picture never wedges on its
metadata; switching the signal clears it, before the static one. The TV
does the mapping: frames go out as they are. The information panel says
HDR10+ only once metadata went out, HDR10 and why until then.

Only our Raspberry Pi 5 kernel has the property (the board's patch 0002).
On one TV that takes HDR10+ (a Xiaomi), its HDMI receiver reported HDR10+
for HDR10+ video and HDR10 for HDR10 video, with the 10-bit RGB sent here
and with 12-bit YCbCr 4:2:2. Linux has none (`HDR_OUTPUT_METADATA` is
static type 1 only), so with stock i915 and amdgpu HDR10+ video gets its
HDR10 signal (the PQ picture as it is, no tone mapping), and the
information panel and Settings say why.

*Packed by us, not the kernel.* The infoframe isn't the file's metadata
but that rounded to a byte or so a value, by rules no public standard
gives. `matte-display`'s `hdr10plus` does it: the metadata is a file's, and
its variable-length bits are better read in memory-safe code that tests can
reach; and `HDR_OUTPUT_METADATA` is packed by userspace too. The kernel
checks what it can (the OUI, reserved bits, the number of anchors, a PQ
signal on HDMI, no 3D) and sends it.

*The infoframe* (81 01 1B), after the checksum:

| Byte | What |
| --- | --- |
| 1-3 | 8B 84 90, the OUI 90-84-8B, low byte first |
| 4 | version (bits 7-6), target peak in 32 nits (5-1) |
| 5 | average of the brightest component, in 16 nits |
| 6-14 | nine percentiles, in 16 nits; since version 1 the third is a percentage |
| 15-17 | number of anchors (4 bits), knee x and y (10 bits each) |
| 18-26 | nine Bézier anchors, 8 bits each |
| 27 | bit 7: graphics in the picture; bit 6: metadata not delayed |

The layout and rounding are those of Amlogic's HDMI output
([`hdmitx_set_hdr10plus_pkt`](https://github.com/CoreELEC/common_drivers/blob/0cd0aa43f213e85b38ce0dbec75471e35419d6fc/drivers/media/vout/hdmitx20/hdmi_tx_main.c)
and
[`hdr10_plus_hdmitx_vsif_parser`](https://github.com/CoreELEC/common_drivers/blob/0cd0aa43f213e85b38ce0dbec75471e35419d6fc/drivers/media/enhancement/amvecm/hdr/am_hdr10_plus.c)):
ours gives the same bytes on 20,000 random scenes. The HDMI inputs of
Amlogic (`vsi_hdr10p`) and Allwinner
([`HdmiRxPacket_Parse_VSI_HDR10_Plus`](https://github.com/sam-yangjj/tina-v821-v1.3-bsp/blob/4f82c3bed72342d306e1b14755f9618a6ca7a504/drivers/tvin/hdmirx/aw_hdmirx_core/THDMIRx_Packet.c))
read the same layout. The standard (CTA-861-H) wasn't checked. Ours, not
from a source:

- a curve with more than nine anchors is left out (Amlogic cuts it
  short, which makes another curve);
- metadata with fewer than nine percentiles, or of a version after 1,
  isn't sent;
- only the whole picture's window is used, there being room for one;
- bit 7 of byte 27 stays 0 with our controls over the video, as Amlogic's.

*One vendor infoframe.* HDR10+ and HDMI's own (4K at 24, 25 and 30 Hz,
and 3D) are the same packet, and only one goes out. The kernel refuses
HDR10+ with 3D; in those 4K modes HDR10+ takes the place of HDMI's, and
the AVI infoframe gives the mode instead (its VIC, 93 to 95 and 98). The
two change together when the first metadata goes out, which a TV may show. vc4 writes
the new infoframe in a spare packet slot, then switches slots: rewriting
the one in use would stop it for a frame at each scene.

**Not done.** Dolby Vision (its HDR10 base layer plays, as HDR10). HLG
video on a TV that accepts only HDR10 is tone-mapped rather than converted
to PQ. The whole path is on the CPU; the plane path (decision 0003) will
put frames on a KMS plane instead.

**Since.** [Decision 0044](0044-rendering.md): where the GPU draws the UI,
it also makes the 10-bit HDR frame (video in the signal as it is, the UI
converted by a shader) and the UI plane's buffer above video; the CPU
conversion stays for the software renderer.
