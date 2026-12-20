//! Asset cache (spec §11.3): the same file is decoded once and shared.
//!
//! **Release policy (spec §21 item 10).** The cache holds only `Weak` references. An asset lives
//! as long as something uses it (a Texture/Sprite/entity); when the last user is dropped the
//! asset is freed and its GPU copy goes through the renderer's destroy queue. There is no
//! separate "unload" step and no leak from forgotten entries. `clear` just forgets the entries so
//! a later load decodes again.
//!
//! The key contains the file's canonical path, size and modification time, so editing a file on
//! disk makes the next load decode the new content instead of returning the stale asset.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::UNIX_EPOCH;

use super::AssetError;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileKey {
    path: PathBuf,
    modified_nanos: Option<u128>,
    len: u64,
    /// Distinguishes variants of one file (e.g. the texture filter).
    variant: u8,
}

impl FileKey {
    pub fn of(path: &str, variant: u8) -> Result<Self, AssetError> {
        let meta = std::fs::metadata(path).map_err(|_| AssetError::NotFound(path.to_owned()))?;
        if !meta.is_file() {
            return Err(AssetError::NotFound(path.to_owned()));
        }
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
        let modified_nanos = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos());
        Ok(Self { path: canonical, modified_nanos, len: meta.len(), variant })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Entries whose asset is still alive.
    pub alive: usize,
    pub hits: u64,
    pub misses: u64,
}

pub struct Cache<T> {
    map: Mutex<HashMap<FileKey, Weak<T>>>,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl<T> Default for Cache<T> {
    fn default() -> Self {
        Self { map: Mutex::new(HashMap::new()), hits: AtomicU64::new(0), misses: AtomicU64::new(0) }
    }
}

impl<T> Cache<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<FileKey, Weak<T>>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, key: &FileKey) -> Option<Arc<T>> {
        let found = self.lock().get(key).and_then(Weak::upgrade);
        match found {
            Some(_) => self.hits.fetch_add(1, Ordering::Relaxed),
            None => self.misses.fetch_add(1, Ordering::Relaxed),
        };
        found
    }

    pub fn insert(&self, key: FileKey, asset: &Arc<T>) {
        let mut map = self.lock();
        if map.len() >= 256 {
            map.retain(|_, w| w.strong_count() > 0); // drop entries of freed assets
        }
        map.insert(key, Arc::downgrade(asset));
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    pub fn stats(&self) -> CacheStats {
        CacheStats {
            alive: self.lock().values().filter(|w| w.strong_count() > 0).count(),
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str, content: &[u8]) -> String {
        let p = std::env::temp_dir().join(format!("pyxora_cache_{}_{name}", std::process::id()));
        std::fs::write(&p, content).unwrap();
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn same_file_same_key_different_variant_different_key() {
        let f = temp_file("a.bin", b"hello");
        assert_eq!(FileKey::of(&f, 0).unwrap(), FileKey::of(&f, 0).unwrap());
        assert_ne!(FileKey::of(&f, 0).unwrap(), FileKey::of(&f, 1).unwrap());
    }

    #[test]
    fn different_paths_to_one_file_share_a_key() {
        let f = temp_file("b.bin", b"hello");
        let dotted = format!("{}/./{}", std::env::temp_dir().display(), std::path::Path::new(&f).file_name().unwrap().to_string_lossy());
        assert_eq!(FileKey::of(&f, 0).unwrap(), FileKey::of(&dotted, 0).unwrap());
    }

    #[test]
    fn a_changed_file_gets_a_new_key() {
        let f = temp_file("c.bin", b"one");
        let before = FileKey::of(&f, 0).unwrap();
        std::fs::write(&f, b"longer content").unwrap();
        assert_ne!(before, FileKey::of(&f, 0).unwrap());
    }

    #[test]
    fn missing_files_and_directories_are_not_found() {
        assert!(matches!(FileKey::of("/definitely/not/here.png", 0), Err(AssetError::NotFound(_))));
        assert!(matches!(FileKey::of(&std::env::temp_dir().to_string_lossy(), 0), Err(AssetError::NotFound(_))));
    }

    #[test]
    fn cache_holds_weak_references_only() {
        let f = temp_file("d.bin", b"x");
        let key = FileKey::of(&f, 0).unwrap();
        let cache: Cache<String> = Cache::default();
        assert!(cache.get(&key).is_none());
        let a = Arc::new("asset".to_owned());
        cache.insert(key.clone(), &a);
        let b = cache.get(&key).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(cache.stats(), CacheStats { alive: 1, hits: 1, misses: 1 });
        drop((a, b));
        assert!(cache.get(&key).is_none(), "freed once the last user is gone");
        assert_eq!(cache.stats().alive, 0);
    }

    #[test]
    fn clear_forgets_entries_but_not_live_assets() {
        let f = temp_file("e.bin", b"x");
        let key = FileKey::of(&f, 0).unwrap();
        let cache: Cache<String> = Cache::default();
        let a = Arc::new("asset".to_owned());
        cache.insert(key.clone(), &a);
        cache.clear();
        assert!(cache.get(&key).is_none());
        assert_eq!(*a, "asset");
    }
}
