# 0055: Usage reports: a count of boxes, and what plays if the viewer agrees

**Decision.** The box sends two kinds of usage reports, as JSON, to the
https `endpoint` of policy/telemetry.toml (issue #94). With no endpoint,
the default until a server exists, nothing is sent and nothing is kept.

- **The count of boxes** (not a setting). Once every `every_hours` (24):
  a random id made on the box and kept in `/data/telemetry/id` (never
  derived from the hardware: reflashing makes a new one), the system's
  version, and what it runs on (the CPU architecture and the board's
  model from the device tree, a model and never a serial number). It is
  how many boxes run the system, and on what, is known.
- **Playback reports** (Settings > System > *Share playback data*, off by
  default). The player keeps a record of each video it opens: video
  codec, size, frame rate, SDR/HDR10/HLG, decoded on the GPU or the CPU,
  the audio codec and channels, and whether it played or failed (as a
  kind: decoder, format, network, other). They go with the next count.
  Never a title, a file name, a URL, a server or the error's text (which
  may name them). Turned off, what was kept is deleted and nothing more
  is kept.

**Where.** netd sends them (`matte-telemetry::run`, a thread asleep between
reports; a failed send is tried again an hour later; nothing before the
clock is set). The player keeps the records (`record_playback`), at most
`max_playback_records` (200), the oldest dropped first, in
`/data/telemetry/playback.jsonl`. What was sent last is kept as sent in
`/data/telemetry/last.json`.

**Why the count isn't a choice.** The issue asks for it to be required:
knowing how many boxes there are (and on which boards and versions) is
what decides what to support. It is kept to what that needs: no IP, model
of TV, apps, or usage time is in it. What the server keeps of the request
(its IP address) is the server's policy, to be written with it.

**Not done.** The server; a page in Settings showing the last report as
sent (`last_report()` is there for it); a way to reset the id.
