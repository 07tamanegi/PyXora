//! Platform layer: window and OpenGL context ownership (spec §4.2, §25).
//! OS-specific code, if ever needed, goes in `macos/` and `linux/` submodules.

pub mod context;
