//! CPU-side assets (spec §11.4). GPU copies are owned by the Renderer.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use thiserror::Error;

use crate::renderer::queue;

pub mod cache;
pub mod loader;

use cache::{Cache, FileKey};
use loader::{AsyncLoads, Handle};

#[derive(Debug, Error)]
pub enum AssetError {
    #[error("asset not found: {0}")]
    NotFound(String),
    #[error("failed to decode image {path}: {reason}")]
    Decode { path: String, reason: String },
    #[error("invalid image data: expected {expected} bytes, got {got}")]
    BadData { expected: usize, got: usize },
    #[error("{0}")]
    Internal(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Linear,
    Nearest,
}

/// Decoded RGBA8 image plus a unique id. When the last `Arc` is dropped the id
/// is pushed to the Renderer's destroy queue, so the GPU copy is freed on the
/// thread that owns the GL context (spec §21 item 11).
#[derive(Debug)]
pub struct TextureAsset {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub filter: Filter,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Texture sub-rectangle in pixels: `(x, y, width, height)`.
pub type Region = (f32, f32, f32, f32);

impl TextureAsset {
    /// Region must be a non-empty rectangle inside the texture.
    pub fn check_region(&self, r: Region) -> Result<(), String> {
        let (x, y, w, h) = r;
        let ok = w > 0.0 && h > 0.0 && x >= 0.0 && y >= 0.0
            && x + w <= self.width as f32 && y + h <= self.height as f32;
        if ok {
            Ok(())
        } else {
            Err(format!(
                "region {r:?} must be a non-empty rectangle inside the {}x{} texture",
                self.width, self.height
            ))
        }
    }

    /// Normalised `(u0, v0, u1, v1)` for a region, or the whole texture.
    pub fn uv(&self, region: Option<Region>) -> [f32; 4] {
        match region {
            Some((x, y, w, h)) => {
                let (tw, th) = (self.width as f32, self.height as f32);
                [x / tw, y / th, (x + w) / tw, (y + h) / th]
            }
            None => [0.0, 0.0, 1.0, 1.0],
        }
    }
}

impl TextureAsset {
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>, filter: Filter) -> Result<Arc<Self>, AssetError> {
        let expected = width as usize * height as usize * 4;
        if rgba.len() != expected || width == 0 || height == 0 {
            return Err(AssetError::BadData { expected, got: rgba.len() });
        }
        Ok(Arc::new(Self { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), width, height, rgba, filter }))
    }

    /// Load an image. The same file (and filter) returns the *same* asset while any user of it is
    /// alive, so sprites built from one path share a texture and batch together.
    pub fn load(path: &str, filter: Filter) -> Result<Arc<Self>, AssetError> {
        let key = FileKey::of(path, filter as u8)?;
        if let Some(hit) = TEXTURES.get(&key) {
            return Ok(hit);
        }
        TEXTURE_DECODES.fetch_add(1, Ordering::Relaxed);
        let img = image::open(path)
            .map_err(|e| AssetError::Decode { path: path.to_owned(), reason: e.to_string() })?
            .into_rgba8();
        let (w, h) = img.dimensions();
        let asset = Self::from_rgba(w, h, img.into_raw(), filter)?;
        TEXTURES.insert(key, &asset);
        Ok(asset)
    }
}

static TEXTURES: LazyLock<Cache<TextureAsset>> = LazyLock::new(Cache::default);
static TEXTURE_DECODES: AtomicU64 = AtomicU64::new(0);

/// How many images were actually decoded from disk (cache hits and shared in-flight loads do not count).
pub fn texture_decodes() -> u64 {
    TEXTURE_DECODES.load(Ordering::Relaxed)
}
static TEXTURE_LOADS: LazyLock<Arc<AsyncLoads<FileKey, TextureAsset>>> = LazyLock::new(|| Arc::new(AsyncLoads::default()));

/// Start loading an image on a worker thread (decoding only; the GPU copy is made later on the
/// main thread). A cached image is returned already finished; concurrent requests for one file share
/// a single decode.
pub fn load_texture_async(path: &str, filter: Filter) -> Arc<Handle<TextureAsset>> {
    let key = match FileKey::of(path, filter as u8) {
        Ok(k) => k,
        Err(e) => return Handle::failed(e.to_string()),
    };
    let owned = path.to_owned();
    TEXTURE_LOADS.request(key.clone(), || TEXTURES.get(&key), move || TextureAsset::load(&owned, filter))
}

pub fn texture_cache_stats() -> cache::CacheStats {
    TEXTURES.stats()
}

pub fn texture_loads_in_flight() -> usize {
    TEXTURE_LOADS.in_flight()
}

/// Forget cached entries (live textures keep working; the next load decodes again).
pub fn clear_texture_cache() {
    TEXTURES.clear();
}

impl Drop for TextureAsset {
    fn drop(&mut self) {
        queue::request_texture_destroy(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn png(name: &str, w: u32, h: u32, rgba: [u8; 4]) -> String {
        let p = std::env::temp_dir().join(format!("pyxora_assets_{}_{name}.png", std::process::id()));
        image::RgbaImage::from_pixel(w, h, image::Rgba(rgba)).save(&p).unwrap();
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn loading_the_same_file_twice_shares_one_asset() {
        let f = png("share", 4, 2, [1, 2, 3, 255]);
        let (a, b) = (TextureAsset::load(&f, Filter::Nearest).unwrap(), TextureAsset::load(&f, Filter::Nearest).unwrap());
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!((a.width, a.height), (4, 2));
        assert_eq!(&a.rgba[..4], &[1, 2, 3, 255]);
    }

    #[test]
    fn a_different_filter_is_a_different_asset() {
        let f = png("filters", 2, 2, [9, 9, 9, 255]);
        let (a, b) = (TextureAsset::load(&f, Filter::Nearest).unwrap(), TextureAsset::load(&f, Filter::Linear).unwrap());
        assert!(!Arc::ptr_eq(&a, &b) && a.id != b.id);
    }

    #[test]
    fn a_freed_asset_is_decoded_again_and_its_id_is_new() {
        let f = png("freed", 2, 2, [5, 5, 5, 255]);
        let first_id = TextureAsset::load(&f, Filter::Nearest).unwrap().id; // dropped immediately
        let again = TextureAsset::load(&f, Filter::Nearest).unwrap();
        assert_ne!(again.id, first_id);
    }

    #[test]
    fn dropping_the_last_user_queues_the_gpu_copy_for_destruction() {
        let f = png("gpu", 2, 2, [7, 7, 7, 255]);
        let a = TextureAsset::load(&f, Filter::Nearest).unwrap();
        let id = a.id;
        crate::renderer::queue::take_destroy_requests(); // drain unrelated requests
        let keep = a.clone();
        drop(a);
        assert!(!crate::renderer::queue::take_destroy_requests().contains(&id), "still in use");
        drop(keep);
        assert!(crate::renderer::queue::take_destroy_requests().contains(&id), "released with the last user");
    }

    #[test]
    fn an_edited_file_is_reloaded_instead_of_served_stale() {
        let f = png("edit", 2, 2, [10, 0, 0, 255]);
        let old = TextureAsset::load(&f, Filter::Nearest).unwrap();
        image::RgbaImage::from_pixel(3, 3, image::Rgba([0, 20, 0, 255])).save(&f).unwrap();
        let new = TextureAsset::load(&f, Filter::Nearest).unwrap();
        assert!(!Arc::ptr_eq(&old, &new));
        assert_eq!((new.width, new.height), (3, 3));
    }

    #[test]
    fn async_load_decodes_on_a_worker_and_shares_with_the_sync_cache() {
        let f = png("async", 8, 8, [4, 5, 6, 255]);
        let h = load_texture_async(&f, Filter::Nearest);
        assert!(h.wait(Some(Duration::from_secs(10))));
        let loader::LoadState::Ready(a) = h.state() else { panic!("not ready: {:?}", h.state().clone_failed()) };
        assert_eq!((a.width, a.height), (8, 8));
        assert!(Arc::ptr_eq(&a, &TextureAsset::load(&f, Filter::Nearest).unwrap()), "sync load hits the async result");
        let again = load_texture_async(&f, Filter::Nearest);
        assert!(matches!(again.state(), loader::LoadState::Ready(_)), "cache hit is ready at once");
    }

    #[test]
    fn async_load_of_bad_input_fails_with_a_reason() {
        let missing = load_texture_async("/no/such/file.png", Filter::Linear);
        assert!(matches!(missing.state(), loader::LoadState::Failed(m) if m.contains("not found")));
        let junk = std::env::temp_dir().join(format!("pyxora_junk_{}.png", std::process::id()));
        std::fs::write(&junk, b"this is not an image").unwrap();
        let h = load_texture_async(&junk.to_string_lossy(), Filter::Linear);
        assert!(h.wait(Some(Duration::from_secs(10))));
        assert!(matches!(h.state(), loader::LoadState::Failed(m) if m.contains("decode")));
    }

    impl<T> loader::LoadState<T> {
        fn clone_failed(&self) -> String {
            match self { loader::LoadState::Failed(m) => m.clone(), loader::LoadState::Pending => "pending".into(), _ => "ready".into() }
        }
    }
}
