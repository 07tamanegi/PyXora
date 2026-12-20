//! Used when built without the `audio` cargo feature: the same API, but nothing can play.

use std::sync::Arc;

use super::{AudioError, PlayOptions, PlayState};
use crate::assets::cache::CacheStats;
use crate::assets::loader::Handle;

const WHY: &str = "pyxora was built without the `audio` feature";

pub struct SoundAsset {
    pub path: String,
}

impl SoundAsset {
    pub fn duration(&self) -> f64 { 0.0 }
    pub fn frames(&self) -> usize { 0 }
    pub fn sample_rate(&self) -> u32 { 0 }
    pub fn from_bytes(_: Vec<u8>) -> Result<Arc<Self>, AudioError> { Err(AudioError::Unavailable(WHY.into())) }
    pub fn load(_: &str) -> Result<Arc<Self>, AudioError> { Err(AudioError::Unavailable(WHY.into())) }
}

pub fn load_sound_async(_: &str) -> Arc<Handle<SoundAsset>> {
    Handle::failed(WHY.into())
}
pub fn sound_decodes() -> u64 { 0 }
pub fn sound_loads_in_flight() -> usize { 0 }
pub fn sound_cache_stats() -> CacheStats { CacheStats::default() }
pub fn clear_sound_cache() {}

#[derive(Clone)]
pub struct Playback;

impl Playback {
    pub fn inert() -> Self { Self }
    pub fn state(&self) -> PlayState { PlayState::Unavailable }
    pub fn position(&self) -> f64 { 0.0 }
    pub fn pause(&self, _: f64) {}
    pub fn resume(&self, _: f64) {}
    pub fn stop(&self, _: f64) {}
    pub fn set_volume(&self, _: f32) {}
    pub fn set_pitch(&self, _: f64) {}
    pub fn seek(&self, _: f64) {}
}

pub struct AudioState {
    pub strict: bool,
    master: f32,
}

impl Default for AudioState {
    fn default() -> Self { Self::new() }
}

impl AudioState {
    pub fn new() -> Self { Self { strict: false, master: 1.0 } }
    pub fn with_mock(_: u32) -> Result<Self, AudioError> { Err(AudioError::Unavailable(WHY.into())) }
    pub fn use_mock(&mut self, _: u32) -> Result<(), AudioError> { Err(AudioError::Unavailable(WHY.into())) }
    pub fn available(&mut self) -> bool { false }
    pub fn error(&self) -> Option<&str> { Some(WHY) }
    pub fn master_volume(&self) -> f32 { self.master }
    pub fn set_master_volume(&mut self, v: f32) { self.master = v; }
    pub fn play(&mut self, _: &SoundAsset, _: PlayOptions) -> Result<Playback, AudioError> {
        if self.strict { Err(AudioError::Unavailable(WHY.into())) } else { Ok(Playback::inert()) }
    }
    pub fn stop_all(&mut self, _: f64) {}
    pub fn advance(&mut self, _: f64) -> Result<(), AudioError> { Err(AudioError::Unavailable(WHY.into())) }
    pub fn is_mock(&self) -> bool { false }
}
