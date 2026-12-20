# Third-party notices

Pyxora itself is MIT licensed (see `LICENSE`). A built wheel also contains compiled code from the Rust
crates below. Regenerate this summary with `python tools/license_report.py` before every release
(spec §16): it walks the real dependency tree for the current platform.

## Summary of the dependency tree (Linux x86_64, default features)

292 crates (counted by `tools/license_report.py`). By licence family: MIT, Apache-2.0, ISC, BSD-2/3-Clause, Zlib, Unlicense and 0BSD
(all permissive, many offered as "MIT OR Apache-2.0" choices) make up everything except the items below.
There is no GPL and no LGPL-only code. Targets other than Linux (macOS CoreAudio, Windows) pull in
additional platform crates that have not been audited yet.

## Items that need attention

| Crate(s) | Licence | Why it is here |
|---|---|---|
| `symphonia` and `symphonia-*` (10 crates) | **MPL-2.0** | audio decoding (WAV, OGG Vorbis, MP3, FLAC) via Kira |
| `triple_buffer` | **MPL-2.0** | lock-free state exchange inside Kira |
| `r-efi` | MIT OR Apache-2.0 OR LGPL-2.1-or-later | licensee's choice; Pyxora uses it under MIT / Apache-2.0 |

**MPL-2.0 is a file-level (weak) copyleft licence.** Linking these crates into Pyxora and distributing
the result is allowed and does not make Pyxora itself MPL. The obligations are: keep their licence
notices, and if you *modify* those crates' own source files, make those modified files available under
MPL-2.0. Pyxora does not modify them. The unmodified sources are available at
<https://github.com/pdeljanov/Symphonia> and <https://github.com/HadrienG2/triple-buffer>
(as published on crates.io under the versions in `Cargo.lock`).

## Fonts and text

* [`fontdue`](https://github.com/mooman219/fontdue) 0.9 (MIT OR Apache-2.0 OR Zlib) and its dependency
  `ttf-parser` (MIT OR Apache-2.0): rasterise TrueType / OpenType fonts that **you** supply. Pyxora does not
  bundle any font file.
* [`font8x8`](https://github.com/embed-rs/font8x8-rs) 0.3 (MIT): the built-in pixel font. Per the crate's own
  README, the glyph bitmaps derive from the IBM VGA fonts and Daniel Hepper's `font8x8` (both public domain).

## Audio

Playback uses [Kira](https://github.com/tesselode/kira) 0.12 (MIT OR Apache-2.0) with the `cpal` backend.
The default Kira features `cpal-realtime` / `cpal-realtime-dbus` are switched off: they would require
libdbus on Linux and add another MPL-2.0 crate (`audio_thread_priority`) for realtime thread priority.

## Not verified

* Whether the macOS and Windows dependency sets contain anything beyond the families above.
* Licence texts bundled inside the wheel (maturin can collect them; this is not configured yet).
