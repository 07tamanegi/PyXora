use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use kira::backend::mock::{MockBackend, MockBackendSettings};
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::sound::{self, FromFileError};
use kira::{AudioManager, AudioManagerSettings, DefaultBackend, Decibels, PlaybackRate, Tween};

use super::{AudioError, PlayOptions, PlayState};
use crate::assets::cache::{Cache, FileKey};
use crate::assets::loader::{AsyncLoads, Handle};
use crate::assets::AssetError;

// ---- sounds (decoded, cached assets) -----------------------------------------------------------

/// A fully decoded sound. Cloning the data is cheap (shared frames).
pub struct SoundAsset {
    pub data: StaticSoundData,
    pub path: String,
}

impl SoundAsset {
    pub fn duration(&self) -> f64 {
        self.data.duration().as_secs_f64()
    }

    pub fn frames(&self) -> usize {
        self.data.num_frames()
    }

    pub fn sample_rate(&self) -> u32 {
        self.data.sample_rate
    }

    /// Decode from memory (used by tests and tools); not cached.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Arc<Self>, AudioError> {
        let data = StaticSoundData::from_cursor(std::io::Cursor::new(bytes))
            .map_err(|e| AudioError::Decode { path: "<memory>".into(), reason: e.to_string() })?;
        Ok(Arc::new(Self { data, path: "<memory>".into() }))
    }

    /// Load and decode a file. The same file returns the same asset while anything uses it.
    pub fn load(path: &str) -> Result<Arc<Self>, AudioError> {
        let key = FileKey::of(path, 0).map_err(|_| AudioError::NotFound(path.to_owned()))?;
        if let Some(hit) = SOUNDS.get(&key) {
            return Ok(hit);
        }
        SOUND_DECODES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let data = StaticSoundData::from_file(path).map_err(|e| match e {
            FromFileError::IoError(io) if io.kind() == std::io::ErrorKind::NotFound => AudioError::NotFound(path.to_owned()),
            other => AudioError::Decode { path: path.to_owned(), reason: other.to_string() },
        })?;
        let asset = Arc::new(Self { data, path: path.to_owned() });
        SOUNDS.insert(key, &asset);
        Ok(asset)
    }
}

static SOUNDS: LazyLock<Cache<SoundAsset>> = LazyLock::new(Cache::default);
static SOUND_DECODES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many sounds were actually decoded from disk.
pub fn sound_decodes() -> u64 {
    SOUND_DECODES.load(std::sync::atomic::Ordering::Relaxed)
}
static SOUND_LOADS: LazyLock<Arc<AsyncLoads<FileKey, SoundAsset>>> = LazyLock::new(|| Arc::new(AsyncLoads::default()));

pub fn load_sound_async(path: &str) -> Arc<Handle<SoundAsset>> {
    let key = match FileKey::of(path, 0) {
        Ok(k) => k,
        Err(e) => return Handle::failed(e.to_string()),
    };
    let owned = path.to_owned();
    SOUND_LOADS.request(key.clone(), || SOUNDS.get(&key), move || {
        SoundAsset::load(&owned).map_err(|e| AssetError::Internal(e.to_string()))
    })
}

pub fn sound_loads_in_flight() -> usize {
    SOUND_LOADS.in_flight()
}

pub fn sound_cache_stats() -> crate::assets::cache::CacheStats {
    SOUNDS.stats()
}

pub fn clear_sound_cache() {
    SOUNDS.clear();
}

// ---- playback -----------------------------------------------------------------------------------

fn to_db(amplitude: f32) -> Decibels {
    if amplitude.is_finite() && amplitude > 0.001 {
        Decibels(20.0 * amplitude.log10())
    } else {
        Decibels::SILENCE
    }
}

fn tween(fade: f64) -> Tween {
    Tween { duration: Duration::from_secs_f64(fade.clamp(0.0, 60.0)), ..Default::default() }
}

/// Handle to one playing instance of a sound. Cloning shares the instance. Dropping a `Playback`
/// does **not** stop the sound (fire-and-forget); stop it explicitly.
#[derive(Clone)]
pub struct Playback {
    /// `None`: audio was unavailable, so this playback is inert.
    inner: Option<Arc<Mutex<StaticSoundHandle>>>,
}

impl Playback {
    pub fn inert() -> Self {
        Self { inner: None }
    }

    fn with<R>(&self, f: impl FnOnce(&mut StaticSoundHandle) -> R) -> Option<R> {
        self.inner.as_ref().map(|h| f(&mut h.lock().unwrap_or_else(|e| e.into_inner())))
    }

    pub fn state(&self) -> PlayState {
        use kira::sound::PlaybackState as K;
        match self.with(|h| h.state()) {
            None => PlayState::Unavailable,
            Some(K::Playing | K::Resuming) => PlayState::Playing,
            Some(K::Pausing | K::Paused | K::WaitingToResume) => PlayState::Paused,
            Some(K::Stopping | K::Stopped) => PlayState::Stopped,
        }
    }

    /// Seconds from the start of the sound.
    pub fn position(&self) -> f64 {
        self.with(|h| h.position()).unwrap_or(0.0)
    }

    pub fn pause(&self, fade: f64) {
        self.with(|h| h.pause(tween(fade)));
    }

    pub fn resume(&self, fade: f64) {
        self.with(|h| h.resume(tween(fade)));
    }

    pub fn stop(&self, fade: f64) {
        self.with(|h| h.stop(tween(fade)));
    }

    pub fn set_volume(&self, amplitude: f32) {
        self.with(|h| h.set_volume(to_db(amplitude), Tween::default()));
    }

    pub fn set_pitch(&self, factor: f64) {
        self.with(|h| h.set_playback_rate(PlaybackRate(factor), Tween::default()));
    }

    pub fn seek(&self, seconds: f64) {
        self.with(|h| h.seek_to(seconds.max(0.0)));
    }
}

// ---- engine ---------------------------------------------------------------------------------------

enum Driver {
    Device(AudioManager<DefaultBackend>),
    /// Test driver: time only advances when `advance` is called.
    Mock { manager: AudioManager<MockBackend>, sample_rate: u32 },
}

pub struct AudioState {
    driver: Option<Driver>,
    attempted: bool,
    init_error: Option<String>,
    warned: bool,
    /// When true, `play` raises instead of returning an inert playback if audio is unavailable.
    pub strict: bool,
    master: f32,
    active: Vec<Weak<Mutex<StaticSoundHandle>>>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioState {
    pub fn new() -> Self {
        Self { driver: None, attempted: false, init_error: None, warned: false, strict: false, master: 1.0, active: Vec::new() }
    }

    /// A state driven by the mock backend, for deterministic tests without an audio device.
    pub fn with_mock(sample_rate: u32) -> Result<Self, AudioError> {
        let mut s = Self::new();
        s.use_mock(sample_rate)?;
        Ok(s)
    }

    pub fn use_mock(&mut self, sample_rate: u32) -> Result<(), AudioError> {
        if sample_rate == 0 {
            return Err(AudioError::Engine("sample_rate must be greater than 0".into()));
        }
        let settings = AudioManagerSettings::<MockBackend> {
            backend_settings: MockBackendSettings { sample_rate },
            ..Default::default()
        };
        let manager = AudioManager::<MockBackend>::new(settings).map_err(|e| AudioError::Engine(format!("{e:?}")))?;
        self.driver = Some(Driver::Mock { manager, sample_rate });
        self.attempted = true;
        self.init_error = None;
        self.apply_master();
        Ok(())
    }

    /// Open the default audio device once. Returns whether audio is available.
    fn ensure(&mut self) -> bool {
        if self.driver.is_none() && !self.attempted {
            self.attempted = true;
            match AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()) {
                Ok(m) => {
                    self.driver = Some(Driver::Device(m));
                    self.apply_master();
                }
                Err(e) => self.init_error = Some(e.to_string()),
            }
        }
        self.driver.is_some()
    }

    /// Whether audio can be used (opens the device on first call).
    pub fn available(&mut self) -> bool {
        self.ensure()
    }

    pub fn error(&self) -> Option<&str> {
        self.init_error.as_deref()
    }

    pub fn master_volume(&self) -> f32 {
        self.master
    }

    pub fn set_master_volume(&mut self, amplitude: f32) {
        self.master = amplitude;
        self.apply_master();
    }

    fn apply_master(&mut self) {
        let db = to_db(self.master);
        match &mut self.driver {
            Some(Driver::Device(m)) => m.main_track().set_volume(db, Tween::default()),
            Some(Driver::Mock { manager, .. }) => manager.main_track().set_volume(db, Tween::default()),
            None => {}
        }
    }

    pub fn play(&mut self, sound: &SoundAsset, opts: PlayOptions) -> Result<Playback, AudioError> {
        if !self.ensure() {
            let why = self.init_error.clone().unwrap_or_else(|| "no audio device".into());
            if self.strict {
                return Err(AudioError::Unavailable(why));
            }
            if !self.warned {
                self.warned = true;
                eprintln!("pyxora: audio is unavailable ({why}); sounds will not play");
            }
            return Ok(Playback::inert());
        }
        let mut data = sound.data.volume(to_db(opts.volume)).playback_rate(PlaybackRate(opts.pitch));
        if opts.looping {
            data = data.loop_region(..);
        }
        let result = match self.driver.as_mut().expect("ensured") {
            Driver::Device(m) => m.play(data),
            Driver::Mock { manager, .. } => manager.play(data),
        };
        let handle = result.map_err(|e| AudioError::Engine(e.to_string()))?;
        let handle = Arc::new(Mutex::new(handle));
        self.active.retain(|w| w.strong_count() > 0);
        self.active.push(Arc::downgrade(&handle));
        Ok(Playback { inner: Some(handle) })
    }

    pub fn stop_all(&mut self, fade: f64) {
        for w in &self.active {
            if let Some(h) = w.upgrade() {
                h.lock().unwrap_or_else(|e| e.into_inner()).stop(tween(fade));
            }
        }
    }

    /// Mock driver only: render `seconds` of audio so playback positions advance deterministically.
    pub fn advance(&mut self, seconds: f64) -> Result<(), AudioError> {
        match &mut self.driver {
            Some(Driver::Mock { manager, sample_rate }) => {
                let block = 128.0; // Kira's default internal buffer size in frames
                let blocks = (seconds.max(0.0) * *sample_rate as f64 / block).round() as usize;
                for _ in 0..blocks.max(1) {
                    manager.backend_mut().on_start_processing();
                    manager.backend_mut().process();
                }
                Ok(())
            }
            _ => Err(AudioError::Engine("advance() only works with the mock backend".into())),
        }
    }

    pub fn is_mock(&self) -> bool {
        matches!(self.driver, Some(Driver::Mock { .. }))
    }
}

#[allow(dead_code)]
fn _assert_types() {
    let _ = sound::PlaybackState::Playing;
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// A mono 16-bit PCM WAV of `seconds` of a 440 Hz tone.
    fn wav(seconds: f64) -> Vec<u8> {
        let n = (RATE as f64 * seconds) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + n * 2).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&RATE.to_le_bytes());
        out.extend_from_slice(&(RATE * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(n * 2).to_le_bytes());
        for i in 0..n {
            let v = (12000.0 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / RATE as f64).sin()) as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }

    fn mock() -> AudioState {
        AudioState::with_mock(RATE).unwrap()
    }

    fn sound(seconds: f64) -> Arc<SoundAsset> {
        SoundAsset::from_bytes(wav(seconds)).unwrap()
    }

    #[test]
    fn decoding_reports_duration_frames_and_rate() {
        let s = sound(1.0);
        assert_eq!(s.frames(), RATE as usize);
        assert_eq!(s.sample_rate(), RATE);
        assert!((s.duration() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn garbage_and_missing_files_are_distinct_errors() {
        assert!(matches!(SoundAsset::from_bytes(b"not audio at all".to_vec()), Err(AudioError::Decode { .. })));
        assert!(matches!(SoundAsset::load("/no/such/file.wav"), Err(AudioError::NotFound(_))));
        let junk = std::env::temp_dir().join(format!("pyxora_junk_{}.wav", std::process::id()));
        std::fs::write(&junk, b"definitely not a wav").unwrap();
        assert!(matches!(SoundAsset::load(&junk.to_string_lossy()), Err(AudioError::Decode { .. })));
    }

    #[test]
    fn position_advances_with_the_audio_clock_and_the_sound_ends() {
        let mut a = mock();
        let p = a.play(&sound(1.0), PlayOptions::default()).unwrap();
        a.advance(0.01).unwrap();
        assert_eq!(p.state(), PlayState::Playing);
        a.advance(0.49).unwrap();
        assert!((p.position() - 0.5).abs() < 0.02, "position {}", p.position());
        a.advance(0.6).unwrap();
        assert_eq!(p.state(), PlayState::Stopped, "a one-shot ends by itself");
    }

    #[test]
    fn looping_never_ends() {
        let mut a = mock();
        let p = a.play(&sound(0.2), PlayOptions { looping: true, ..Default::default() }).unwrap();
        a.advance(1.0).unwrap();
        assert_eq!(p.state(), PlayState::Playing);
        assert!(p.position() < 0.2 + 1e-3, "position wraps inside the loop: {}", p.position());
    }

    #[test]
    fn pause_freezes_position_and_resume_continues() {
        let mut a = mock();
        let p = a.play(&sound(2.0), PlayOptions::default()).unwrap();
        a.advance(0.3).unwrap();
        p.pause(0.0);
        a.advance(0.05).unwrap();
        assert_eq!(p.state(), PlayState::Paused);
        let frozen = p.position();
        a.advance(0.5).unwrap();
        assert_eq!(p.position(), frozen, "no progress while paused");
        p.resume(0.0);
        a.advance(0.3).unwrap();
        assert_eq!(p.state(), PlayState::Playing);
        assert!(p.position() > frozen + 0.2);
    }

    #[test]
    fn stop_ends_playback_and_seek_moves_it() {
        let mut a = mock();
        let p = a.play(&sound(2.0), PlayOptions::default()).unwrap();
        a.advance(0.1).unwrap();
        p.seek(1.5);
        a.advance(0.05).unwrap();
        assert!(p.position() >= 1.5);
        p.stop(0.0);
        a.advance(0.05).unwrap();
        assert_eq!(p.state(), PlayState::Stopped);
    }

    #[test]
    fn pitch_changes_the_playback_speed() {
        let mut a = mock();
        let slow = a.play(&sound(4.0), PlayOptions { pitch: 0.5, ..Default::default() }).unwrap();
        let fast = a.play(&sound(4.0), PlayOptions { pitch: 2.0, ..Default::default() }).unwrap();
        a.advance(0.5).unwrap();
        assert!((slow.position() - 0.25).abs() < 0.03, "slow {}", slow.position());
        assert!((fast.position() - 1.0).abs() < 0.05, "fast {}", fast.position());
        slow.set_pitch(2.0);
        let before = slow.position();
        a.advance(0.5).unwrap();
        assert!(slow.position() - before > 0.8, "set_pitch must change the speed of a running sound");
    }

    #[test]
    fn independent_instances_of_one_sound() {
        let mut a = mock();
        let s = sound(1.0);
        let first = a.play(&s, PlayOptions::default()).unwrap();
        a.advance(0.4).unwrap();
        let second = a.play(&s, PlayOptions::default()).unwrap();
        a.advance(0.2).unwrap();
        assert!(first.position() > second.position() + 0.3);
        first.stop(0.0);
        a.advance(0.05).unwrap();
        assert_eq!(first.state(), PlayState::Stopped);
        assert_eq!(second.state(), PlayState::Playing, "stopping one instance leaves the other");
    }

    #[test]
    fn stop_all_stops_every_active_sound() {
        let mut a = mock();
        let s = sound(2.0);
        let ps: Vec<_> = (0..3).map(|_| a.play(&s, PlayOptions::default()).unwrap()).collect();
        a.advance(0.1).unwrap();
        a.stop_all(0.0);
        a.advance(0.05).unwrap();
        assert!(ps.iter().all(|p| p.state() == PlayState::Stopped));
    }

    #[test]
    fn dropping_a_playback_handle_does_not_stop_the_sound() {
        let mut a = mock();
        let p = a.play(&sound(2.0), PlayOptions::default()).unwrap();
        let weak_check = p.clone();
        drop(p);
        a.advance(0.2).unwrap();
        assert_eq!(weak_check.state(), PlayState::Playing, "fire-and-forget must keep playing");
    }

    #[test]
    fn volume_conversion_is_in_decibels_with_a_silent_floor() {
        assert_eq!(to_db(1.0).0, 0.0);
        assert!((to_db(0.5).0 - (-6.0206)).abs() < 1e-3);
        assert_eq!(to_db(0.0), Decibels::SILENCE);
        assert_eq!(to_db(-3.0), Decibels::SILENCE);
        assert_eq!(to_db(f32::NAN), Decibels::SILENCE);
        assert!((to_db(2.0).0 - 6.0206).abs() < 1e-3, "above 1.0 is a boost");
    }

    #[test]
    fn unavailable_audio_is_inert_by_default_and_an_error_in_strict_mode() {
        let mut a = AudioState::new();
        a.attempted = true; // pretend opening the device failed
        a.init_error = Some("no device".into());
        let p = a.play(&sound(0.1), PlayOptions::default()).unwrap();
        assert_eq!(p.state(), PlayState::Unavailable);
        p.pause(0.0); p.resume(0.0); p.stop(0.0); p.set_volume(0.5); // all harmless
        assert_eq!(p.position(), 0.0);
        assert!(a.warned, "a warning is printed once (never silently ignored)");
        a.strict = true;
        assert!(matches!(a.play(&sound(0.1), PlayOptions::default()), Err(AudioError::Unavailable(m)) if m.contains("no device")));
        assert_eq!(a.error(), Some("no device"));
    }

    #[test]
    fn master_volume_is_stored_and_advance_requires_the_mock() {
        let mut a = mock();
        a.set_master_volume(0.25);
        assert_eq!(a.master_volume(), 0.25);
        let mut b = AudioState::new();
        assert!(b.advance(0.1).is_err());
        assert!(a.is_mock() && !b.is_mock());
        assert!(AudioState::with_mock(0).is_err());
    }

    #[test]
    fn file_sounds_are_cached_and_shared() {
        let p = std::env::temp_dir().join(format!("pyxora_snd_{}.wav", std::process::id()));
        std::fs::write(&p, wav(0.1)).unwrap();
        let path = p.to_string_lossy().into_owned();
        let (a, b) = (SoundAsset::load(&path).unwrap(), SoundAsset::load(&path).unwrap());
        assert!(Arc::ptr_eq(&a, &b));
        let h = load_sound_async(&path);
        assert!(h.wait(Some(Duration::from_secs(10))));
        assert!(matches!(h.state(), crate::assets::loader::LoadState::Ready(x) if Arc::ptr_eq(&x, &a)));
        assert!(matches!(load_sound_async("/no/such.wav").state(), crate::assets::loader::LoadState::Failed(_)));
    }

    // ---- AudioSource ownership ----------------------------------------------------------------

    use crate::ecs::component::{AudioSource, Transform};
    use crate::ecs::world::World;

    fn source(a: &mut AudioState, secs: f64) -> (AudioSource, Playback) {
        let sound = sound(secs);
        let pb = a.play(&sound, PlayOptions { looping: true, ..Default::default() }).unwrap();
        (AudioSource { sound, volume: 1.0, looping: true, playback: Some(pb.clone()) }, pb)
    }

    #[test]
    fn destroying_an_entity_stops_the_sound_it_started() {
        let mut a = mock();
        let mut w = World::new();
        let e = w.spawn(Transform::default());
        let (src, pb) = source(&mut a, 1.0);
        w.set_audio_source(e, src).unwrap();
        a.advance(0.1).unwrap();
        assert_eq!(pb.state(), PlayState::Playing);
        w.destroy(e).unwrap();
        a.advance(0.1).unwrap();
        assert_eq!(pb.state(), PlayState::Stopped, "a destroyed entity must not leave its sound playing");
    }

    #[test]
    fn removing_or_replacing_the_component_stops_its_sound() {
        let mut a = mock();
        let mut w = World::new();
        let e = w.spawn(Transform::default());
        let (src1, pb1) = source(&mut a, 1.0);
        w.set_audio_source(e, src1).unwrap();
        let (src2, pb2) = source(&mut a, 1.0);
        assert!(w.set_audio_source(e, src2).unwrap(), "replaced");
        a.advance(0.1).unwrap();
        assert_eq!((pb1.state(), pb2.state()), (PlayState::Stopped, PlayState::Playing));
        assert!(w.remove_audio_source(e).unwrap());
        a.advance(0.1).unwrap();
        assert_eq!(pb2.state(), PlayState::Stopped);
    }

    #[test]
    fn clearing_the_world_silences_every_entity_sound() {
        let mut a = mock();
        let mut w = World::new();
        let pbs: Vec<_> = (0..4)
            .map(|_| {
                let e = w.spawn(Transform::default());
                let (src, pb) = source(&mut a, 1.0);
                w.set_audio_source(e, src).unwrap();
                pb
            })
            .collect();
        a.advance(0.1).unwrap();
        w.clear();
        a.advance(0.1).unwrap();
        assert!(pbs.iter().all(|p| p.state() == PlayState::Stopped));
    }
}
