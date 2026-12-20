#!/bin/bash
# Rebuild the development environment on a fresh Ubuntu 24.04 machine (as root).
# Every step below was run successfully in the sandbox where Pyxora v0.1-v0.8 was developed.
#
#   bash scripts/setup_env.sh            # takes a few minutes; then:
#   source scripts/env.sh                # puts Rust and the venv on PATH
#
# What it installs
#   * system packages: ALSA / udev headers (audio + gamepad), Xvfb + ImageMagick + xdotool (window tests),
#     Mesa software OpenGL (llvmpipe), a Japanese font for the CJK text tests
#   * a Python venv with maturin, pytest, uv, zstandard
#   * Rust 1.100 from conda-forge (the distro's Rust 1.75 is too old for current crates)
set -euo pipefail
log() { echo "[$(date +%T)] $*"; }

log "apt packages"
apt-get update >/dev/null
# NOTE: `fonts-japanese-gothic` is a *virtual* package name; naming it makes the whole apt command fail.
apt-get install -y libasound2-dev libudev-dev pkg-config xdotool xvfb imagemagick \
  libgl1-mesa-dri libglx-mesa0 libgl1 libegl1 libegl-mesa0 mesa-utils x11-utils \
  fonts-dejavu-core fonts-ipafont-gothic

# ALSA "null" output: lets the audio engine start on a machine without a sound card. It plays
# instantly (no real-time pacing), so timing-sensitive audio tests use Kira's mock backend instead.
cat > ~/.asoundrc <<'RC'
pcm.!default { type null }
ctl.!default { type hw card 0 }
RC

log "python venv"
python3 -m venv /tmp/venv
/tmp/venv/bin/pip install -q maturin pytest uv zstandard

log "rust toolchain (conda-forge)"
mkdir -p /tmp/rustenv && cd /tmp/rustenv
curl -sfO https://conda.anaconda.org/conda-forge/linux-64/rust-1.100.0-h4b5dc2e_0.conda
curl -sfO https://conda.anaconda.org/conda-forge/noarch/rust-std-x86_64-unknown-linux-gnu-1.100.0-h480d76f_0.conda
/tmp/venv/bin/python - <<'PY'
import glob, tarfile, zipfile, zstandard
for f in glob.glob("/tmp/rustenv/*.conda"):
    z = zipfile.ZipFile(f)
    name = [n for n in z.namelist() if n.startswith("pkg-")][0]       # .conda = zip containing pkg-*.tar.zst
    tarfile.open(fileobj=zstandard.ZstdDecompressor().stream_reader(z.open(name)), mode="r|").extractall("/tmp/rustenv/root")
PY
rm -f /tmp/rustenv/*.conda
PATH=/tmp/rustenv/root/bin LD_LIBRARY_PATH=/tmp/rustenv/root/lib rustc --version

log "done. Next: source scripts/env.sh && cargo test && maturin develop --release && pytest"
