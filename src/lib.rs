//! Pyxora native engine (Rust). Public API lives in the Python package.

pub mod assets;
pub mod audio;
pub mod core;
pub mod ecs;
pub mod input;
pub mod physics;
pub mod platform;
pub mod python;
pub mod renderer;
pub mod text;
pub mod tilemap;

use pyo3::prelude::*;

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<python::game::PyGame>()?;
    m.add_class::<python::texture::PyTexture>()?;
    m.add_class::<python::sprite::PySprite>()?;
    m.add_class::<python::camera::PyCamera>()?;
    m.add_class::<python::input::PyKeyboard>()?;
    m.add_class::<python::input::PyMouse>()?;
    m.add_class::<python::input::PyGamepads>()?;
    m.add_class::<python::input::PyEvent>()?;
    m.add("key", python::input::PyKeyboard)?;
    m.add("mouse", python::input::PyMouse)?;
    m.add("gamepad", python::input::PyGamepads)?;
    m.add_class::<python::ecs::PyEntity>()?;
    m.add_class::<python::ecs::PyTransform>()?;
    m.add_class::<python::ecs::PyBoxCollider>()?;
    m.add_class::<python::ecs::PyTransformRef>()?;
    m.add_class::<python::ecs::PySpriteRef>()?;
    m.add_class::<python::ecs::PyColliderRef>()?;
    m.add_class::<python::ecs::PyWorld>()?;
    m.add_class::<python::ecs::PyCircleCollider>()?;
    m.add_class::<python::ecs::PyRigidbody>()?;
    m.add_class::<python::ecs::PyCircleColliderRef>()?;
    m.add_class::<python::ecs::PyRigidbodyRef>()?;
    m.add_class::<python::physics::PyPhysics>()?;
    m.add_class::<python::tilemap::PyTileMap>()?;
    m.add_class::<python::text::PyFont>()?;
    m.add_function(wrap_pyfunction!(python::text::draw_text, m)?)?;
    m.add_function(wrap_pyfunction!(python::text::draw_rect, m)?)?;
    m.add_function(wrap_pyfunction!(python::text::draw_rect_outline, m)?)?;
    m.add_class::<python::animation::PySpriteSheet>()?;
    m.add_class::<python::animation::PyClip>()?;
    m.add_class::<python::animation::PyAnimator>()?;
    m.add_class::<python::animation::PyAnimatorRef>()?;
    m.add_class::<python::audio::PySound>()?;
    m.add_class::<python::audio::PyPlayback>()?;
    m.add_class::<python::audio::PyAudio>()?;
    m.add_class::<python::audio::PyAudioSource>()?;
    m.add_class::<python::ecs::PyAudioSourceRef>()?;
    m.add_class::<python::assets::PyAssets>()?;
    m.add_class::<python::assets::PyTextureHandle>()?;
    m.add_class::<python::assets::PySoundHandle>()?;
    m.add("AudioError", m.py().get_type_bound::<python::audio::AudioError>())?;
    m.add("AssetError", m.py().get_type_bound::<python::assets::AssetError>())?;
    m.add("audio", python::audio::PyAudio)?;
    m.add("assets", python::assets::PyAssets)?;
    m.add("physics", python::physics::PyPhysics)?;
    m.add("InvalidEntityError", m.py().get_type_bound::<python::ecs::InvalidEntityError>())?;
    m.add("world", python::ecs::PyWorld)?;
    m.add_function(wrap_pyfunction!(python::sprite::draw_sprites, m)?)?;
    Ok(())
}
