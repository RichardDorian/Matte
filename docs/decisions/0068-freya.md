# 0068: Freya instead of Slint: Home drawn with both, and measured

**Status.** Open. The system still draws with Slint. Home exists in Freya
in `src/uibench`, next to the Slint one, to compare them; this records what
was found, for the decision to be taken on.

## Why look

- **Licence.** Slint is GPL-3.0, or royalty-free except in embedded systems,
  or paid, with a royalty for each embedded device. A closed box sold with
  Slint needs the paid one. (Matte is GPL-3.0-or-later today, which the GPL
  option fits.) Freya is MIT, Skia BSD.
- **One language.** Freya's UI is Rust: no `.slint`, no properties to copy
  from one side to the other.
- **Speed.** The hope was that Skia would be faster. See below.

## What was measured

`src/uibench/slint` draws the shell's own `home.slint` and `topbar.slint`,
with the shell's pixel code. `src/uibench/freya` is the same screen in Rust:
same places, colours, fonts, pictures, shadows and curves, checked by eye on
the same frames (`just ui-bench --shots DIR`). Four scenarios: along the apps
with a key held, through the rows, one featured title fading into the next,
and a clock that changes at every frame.

    just ui-bench [--gl] [--4k]   # on a PC
    just ui-bench-vm              # in the QEMU VM

On a cloud machine (2 x86-64 CPUs, no GPU), ms per frame drawn, 1920x1080,
512 frames each, everything on the CPU:

| Scenario | Renderer | Mean | p95 | p99 | > 16.7 ms | > 8.3 ms | RSS (MiB) |
|---|---|---|---|---|---|---|---|
| apps | slint-software | 0.85 | 1.15 | 1.46 | 0 % | 0 % | 65 |
| apps | freya-skia-cpu | 9.69 | 12.94 | 13.27 | 0 % | 64 % | 77 |
| rows | slint-software | 3.55 | 7.45 | 8.83 | 0 % | 2 % | 65 |
| rows | freya-skia-cpu | 18.76 | 25.36 | 28.04 | 71 % | 100 % | 77 |
| featured | slint-software | 29.97 | 46.36 | 47.09 | 92 % | 97 % | 65 |
| featured | freya-skia-cpu | 16.96 | 22.96 | 25.25 | 47 % | 99 % | 77 |
| clock | slint-software | 0.15 | 0.18 | 0.32 | 0 % | 0 % | 65 |
| clock | freya-skia-cpu | 6.44 | 8.15 | 9.04 | 0 % | 4 % | 77 |

3840x2160, 256 frames:

| Scenario | Renderer | Mean | p95 | p99 | > 16.7 ms | > 8.3 ms | RSS (MiB) |
|---|---|---|---|---|---|---|---|
| apps | slint-software | 3.08 | 4.65 | 5.35 | 0 % | 0 % | 226 |
| apps | freya-skia-cpu | 21.97 | 28.92 | 32.95 | 98 % | 100 % | 260 |
| rows | slint-software | 21.56 | 51.56 | 58.13 | 38 % | 85 % | 226 |
| rows | freya-skia-cpu | 71.17 | 99.07 | 109.00 | 100 % | 100 % | 260 |
| featured | slint-software | 122.60 | 164.91 | 170.92 | 100 % | 100 % | 226 |
| featured | freya-skia-cpu | 63.10 | 73.72 | 78.92 | 100 % | 100 % | 260 |
| clock | slint-software | 0.19 | 0.25 | 0.29 | 0 % | 0 % | 226 |
| clock | freya-skia-cpu | 25.05 | 33.12 | 35.34 | 100 % | 100 % | 260 |

One run each, on a shared machine: against an earlier 1080p run, the means
moved by up to 40 %. Read the gaps as orders of size, not to the digit; the
same renderer was ahead in each scenario both times.

- **Without a GPU, Slint is faster where little moves**: about 11 times
  along the apps, 5 in the rows, 40 for the clock. It redraws what changed;
  Freya 0.5 draws the whole screen for any change (its `RenderPipeline` says
  "TODO: Use incremental rendering").
- **Freya is faster when everything changes**: the cross-fade takes half to
  two thirds of Slint's time. Neither holds 60 Hz there.
- **On a GPU: not known.** The one here is llvmpipe, OpenGL drawn by the CPU,
  so these say that both programs work, not which is faster on a box:

| Scenario | Renderer | Mean | p95 | p99 | > 16.7 ms | > 8.3 ms | RSS (MiB) |
|---|---|---|---|---|---|---|---|
| apps | slint-femtovg | 34.34 | 41.57 | 45.31 | 100 % | 100 % | 202 |
| apps | freya-skia-gl | 18.90 | 24.70 | 27.22 | 80 % | 100 % | 198 |
| rows | slint-femtovg | 44.94 | 56.81 | 69.90 | 100 % | 100 % | 221 |
| rows | freya-skia-gl | 38.88 | 49.31 | 53.97 | 99 % | 100 % | 228 |
| featured | slint-femtovg | 44.36 | 54.09 | 58.49 | 100 % | 100 % | 243 |
| featured | freya-skia-gl | 54.60 | 71.04 | 73.25 | 100 % | 100 % | 261 |
| clock | slint-femtovg | 27.88 | 32.13 | 34.95 | 100 % | 100 % | 243 |
| clock | freya-skia-gl | 18.88 | 23.31 | 27.92 | 77 % | 100 % | 262 |

  FemtoVG redraws the whole screen too, so what helps Slint above doesn't
  apply. This is the comparison that decides, as boxes draw on their GPU
  (decision 0044): `just ui-bench --gl` on an Intel or AMD machine.

The programs weigh 8.7 MB (Slint) and 17.6 MB (Freya), without OpenGL.

## What moving to Freya would take

- **All at once in a program.** Slint (its optional Skia renderer) and Freya
  each depend on their own Skia bindings, and cargo refuses two crates that
  link the same library in one dependency graph, used or not. So they can't
  share the workspace either: uibench is two of its own.
- **A backend of our own.** Freya has a winit window and a test runner. As
  with Slint, the shell keeps KMS, so it hosts Freya itself:
  `src/uibench/freya/src/host.rs` does it for drawing, in about 100 lines.
  Input, text entry and frames only when needed aren't in it.
- **Skia built by us.** The prebuilt OpenGL library is linked to libGL and
  libwayland-egl, which the image doesn't have, and only some sets of
  features are prebuilt.
- **7,400 lines of `.slint`** (shell, design system, apps), the translations
  (`@tr`) and the app SDK, whose apps draw with Slint.
- **Freya moves**: 0.6 is in alpha. 0.5 has a core of its own, no
  longer Dioxus's.
