//! Audio (spec §3.3, §21 item 6). Playback is done by Kira 0.12 (MIT OR Apache-2.0; decoders are
//! symphonia, MPL-2.0 — see THIRD_PARTY_NOTICES.md) through cpal: ALSA on Linux, CoreAudio on macOS.
//!
//! Sounds are decoded fully into memory (`Sound`), cached like textures, and can be loaded on a
//! worker thread. The audio device is opened lazily on first use; if there is none the game keeps
//! running, a warning is printed once, and `play` returns an inert playback (`strict` mode raises).
//!
//! Not implemented: streaming of long music files, positional / spatial audio, effects, mixer tracks.

#[cfg(feature = "audio")]
mod engine;
#[cfg(feature = "audio")]
pub use engine::*;

#[cfg(not(feature = "audio"))]
mod stub;
#[cfg(not(feature = "audio"))]
pub use stub::*;

use std::sync::{LazyLock, Mutex, MutexGuard};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("sound not found: {0}")]
    NotFound(String),
    #[error("failed to decode sound {path}: {reason}")]
    Decode { path: String, reason: String },
    #[error("audio is unavailable: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Engine(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Playing,
    /// Paused, or pausing (fading out) because the caller asked for it.
    Paused,
    /// Finished, stopped, or stopping because the caller asked for it.
    Stopped,
    /// Audio is not available on this system, so nothing was ever started.
    Unavailable,
}

impl PlayState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayOptions {
    /// Linear amplitude, 1.0 = unchanged, 0.0 = silent.
    pub volume: f32,
    pub looping: bool,
    /// Playback speed factor; also shifts pitch. 1.0 = unchanged.
    pub pitch: f64,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self { volume: 1.0, looping: false, pitch: 1.0 }
    }
}

static AUDIO: LazyLock<Mutex<AudioState>> = LazyLock::new(|| Mutex::new(AudioState::new()));

/// The process-wide audio state used by the Python API.
pub fn audio() -> MutexGuard<'static, AudioState> {
    AUDIO.lock().unwrap_or_else(|e| e.into_inner())
}
