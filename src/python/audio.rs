// pyo3 0.22's `create_exception!` expands to a `cfg(feature = "gil-refs")` that newer rustc flags.
#![allow(unexpected_cfgs)]

use std::sync::Arc;

use pyo3::create_exception;
use pyo3::exceptions::{PyFileNotFoundError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;

use crate::audio::{self, AudioError as CoreError, PlayOptions, Playback, SoundAsset};

create_exception!(
    _native,
    AudioError,
    PyRuntimeError,
    "Audio is unavailable (strict mode) or the audio engine failed."
);

pub fn to_py(e: CoreError) -> PyErr {
    match e {
        CoreError::NotFound(_) => PyFileNotFoundError::new_err(e.to_string()),
        CoreError::Decode { .. } => PyValueError::new_err(e.to_string()),
        CoreError::Unavailable(_) | CoreError::Engine(_) => AudioError::new_err(e.to_string()),
    }
}

fn amplitude(what: &str, v: f32) -> PyResult<f32> {
    if v.is_finite() && v >= 0.0 { Ok(v) } else { Err(PyValueError::new_err(format!("{what} must be finite and >= 0"))) }
}

fn positive(what: &str, v: f64) -> PyResult<f64> {
    if v.is_finite() && v > 0.0 { Ok(v) } else { Err(PyValueError::new_err(format!("{what} must be finite and greater than 0"))) }
}

fn fade(v: f64) -> PyResult<f64> {
    if v.is_finite() && v >= 0.0 { Ok(v) } else { Err(PyValueError::new_err("fade must be finite and >= 0 seconds")) }
}

/// A sound decoded into memory. The same file returns the same cached data while any Sound,
/// playback or AudioSource uses it. Supported: WAV, OGG Vorbis, MP3, FLAC.
#[pyclass(name = "Sound", module = "pyxora._native")]
pub struct PySound {
    pub asset: Arc<SoundAsset>,
}

#[pymethods]
impl PySound {
    #[new]
    fn new(path: &str) -> PyResult<Self> {
        Ok(Self { asset: SoundAsset::load(path).map_err(to_py)? })
    }

    /// Decode an in-memory file image (not cached).
    #[staticmethod]
    fn from_bytes(data: Vec<u8>) -> PyResult<Self> {
        Ok(Self { asset: SoundAsset::from_bytes(data).map_err(to_py)? })
    }

    /// Length in seconds.
    #[getter]
    fn duration(&self) -> f64 { self.asset.duration() }
    #[getter]
    fn frames(&self) -> usize { self.asset.frames() }
    #[getter]
    fn sample_rate(&self) -> u32 { self.asset.sample_rate() }

    fn __repr__(&self) -> String {
        format!("Sound({:.2}s, {} Hz)", self.asset.duration(), self.asset.sample_rate())
    }
}

/// One playing instance of a Sound. Letting the Python object go does *not* stop the sound.
#[pyclass(name = "Playback", module = "pyxora._native")]
pub struct PyPlayback {
    inner: Playback,
    volume: f32,
    pitch: f64,
}

#[pymethods]
impl PyPlayback {
    /// "playing", "paused", "stopped" or "unavailable" (no audio device). The state follows what
    /// was requested: after `stop(fade=1)` it reads "stopped" immediately, while the fade-out
    /// is still audible.
    #[getter]
    fn state(&self) -> &'static str { self.inner.state().name() }
    #[getter]
    fn playing(&self) -> bool { self.inner.state() == audio::PlayState::Playing }
    /// Seconds from the start of the sound.
    #[getter]
    fn position(&self) -> f64 { self.inner.position() }

    #[getter]
    fn volume(&self) -> f32 { self.volume }
    #[setter]
    fn set_volume(&mut self, v: f32) -> PyResult<()> {
        self.volume = amplitude("volume", v)?;
        self.inner.set_volume(self.volume);
        Ok(())
    }
    #[getter]
    fn pitch(&self) -> f64 { self.pitch }
    #[setter]
    fn set_pitch(&mut self, p: f64) -> PyResult<()> {
        self.pitch = positive("pitch", p)?;
        self.inner.set_pitch(self.pitch);
        Ok(())
    }

    #[pyo3(signature = (fade=0.0))]
    fn pause(&self, fade: f64) -> PyResult<()> { self.inner.pause(self.fade_checked(fade)?); Ok(()) }
    #[pyo3(signature = (fade=0.0))]
    fn resume(&self, fade: f64) -> PyResult<()> { self.inner.resume(self.fade_checked(fade)?); Ok(()) }
    #[pyo3(signature = (fade=0.0))]
    fn stop(&self, fade: f64) -> PyResult<()> { self.inner.stop(self.fade_checked(fade)?); Ok(()) }
    fn seek(&self, seconds: f64) -> PyResult<()> {
        if !seconds.is_finite() {
            return Err(PyValueError::new_err("seconds must be finite"));
        }
        self.inner.seek(seconds);
        Ok(())
    }

    fn __repr__(&self) -> String {
        format!("Playback({}, position={:.2}s)", self.state(), self.position())
    }
}

impl PyPlayback {
    fn fade_checked(&self, f: f64) -> PyResult<f64> { fade(f) }
}

/// Audio output (`px.audio`). The device is opened on first use. Without a device the game keeps
/// running: a warning is printed once and playbacks report state "unavailable" (set `strict = True`
/// to raise `AudioError` instead).
#[pyclass(name = "Audio", module = "pyxora._native", frozen)]
pub struct PyAudio;

#[pymethods]
impl PyAudio {
    /// Whether sounds can be played (opens the audio device on first access).
    #[getter]
    fn available(&self) -> bool { audio::audio().available() }

    /// Why audio is unavailable, or `None`.
    #[getter]
    fn error(&self) -> Option<String> {
        let mut a = audio::audio();
        a.available();
        a.error().map(str::to_owned)
    }

    #[getter]
    fn strict(&self) -> bool { audio::audio().strict }
    #[setter]
    fn set_strict(&self, v: bool) { audio::audio().strict = v; }

    /// Overall volume, linear amplitude (1.0 = unchanged).
    #[getter]
    fn master_volume(&self) -> f32 { audio::audio().master_volume() }
    #[setter]
    fn set_master_volume(&self, v: f32) -> PyResult<()> {
        audio::audio().set_master_volume(amplitude("master_volume", v)?);
        Ok(())
    }

    /// Start a sound and return its playback handle. `pitch` is a speed factor (2.0 = an octave up).
    #[pyo3(signature = (sound, volume=1.0, r#loop=false, pitch=1.0))]
    fn play(&self, sound: PyRef<'_, PySound>, volume: f32, r#loop: bool, pitch: f64) -> PyResult<PyPlayback> {
        let opts = PlayOptions { volume: amplitude("volume", volume)?, looping: r#loop, pitch: positive("pitch", pitch)? };
        let inner = audio::audio().play(&sound.asset, opts).map_err(to_py)?;
        Ok(PyPlayback { inner, volume: opts.volume, pitch: opts.pitch })
    }

    #[pyo3(signature = (fade=0.0))]
    fn stop_all(&self, fade: f64) -> PyResult<()> {
        audio::audio().stop_all(self::fade(fade)?);
        Ok(())
    }

    /// Replace the output device with a silent one whose clock only moves with `advance()`.
    /// For tools and deterministic tests.
    #[pyo3(signature = (sample_rate=44100))]
    fn use_mock_backend(&self, sample_rate: u32) -> PyResult<()> {
        audio::audio().use_mock(sample_rate).map_err(to_py)
    }

    /// Mock backend only: process `seconds` of audio.
    fn advance(&self, seconds: f64) -> PyResult<()> {
        if !(seconds.is_finite() && seconds >= 0.0) {
            return Err(PyValueError::new_err("seconds must be finite and >= 0"));
        }
        audio::audio().advance(seconds).map_err(to_py)
    }
}

// ---- AudioSource component ----------------------------------------------------------------------

/// A sound attached to an entity (`entity.add(px.AudioSource(sound))`). The entity owns what it
/// plays: destroying the entity or removing the component stops the sound.
#[pyclass(name = "AudioSource", module = "pyxora._native")]
#[derive(Clone)]
pub struct PyAudioSource {
    pub sound: Arc<SoundAsset>,
    pub volume: f32,
    pub looping: bool,
    pub autoplay: bool,
}

#[pymethods]
impl PyAudioSource {
    #[new]
    #[pyo3(signature = (sound, volume=1.0, r#loop=false, autoplay=false))]
    fn new(sound: PyRef<'_, PySound>, volume: f32, r#loop: bool, autoplay: bool) -> PyResult<Self> {
        Ok(Self { sound: sound.asset.clone(), volume: amplitude("volume", volume)?, looping: r#loop, autoplay })
    }
}
