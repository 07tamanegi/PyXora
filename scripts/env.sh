# source this file: puts the Rust toolchain and the venv on PATH.
export PATH=/tmp/rustenv/root/bin:/tmp/venv/bin:$PATH
export LD_LIBRARY_PATH=/tmp/rustenv/root/lib
export VIRTUAL_ENV=/tmp/venv
export CARGO_INCREMENTAL=0   # incremental caches filled the disk once (3+ GB); builds are fast enough without
