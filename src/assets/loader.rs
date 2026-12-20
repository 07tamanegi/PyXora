//! Background loading (spec §11.5). Worker threads read files and decode them into CPU data;
//! they never touch OpenGL or Python objects. The renderer creates the GPU copy later, on the
//! main thread, the first time the asset is drawn.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use super::AssetError;

#[derive(Debug)]
pub enum LoadState<T> {
    Pending,
    Ready(Arc<T>),
    Failed(String),
}

// Manual impl: `derive(Clone)` would wrongly require `T: Clone`, but only the `Arc` is cloned.
impl<T> Clone for LoadState<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Pending => Self::Pending,
            Self::Ready(a) => Self::Ready(a.clone()),
            Self::Failed(m) => Self::Failed(m.clone()),
        }
    }
}

/// Shared result slot of one load.
pub struct Handle<T> {
    state: Mutex<LoadState<T>>,
    cv: Condvar,
}

impl<T> Handle<T> {
    fn new(state: LoadState<T>) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(state), cv: Condvar::new() })
    }

    pub fn ready(asset: Arc<T>) -> Arc<Self> {
        Self::new(LoadState::Ready(asset))
    }

    pub fn failed(reason: String) -> Arc<Self> {
        Self::new(LoadState::Failed(reason))
    }

    fn finish(&self, result: Result<Arc<T>, AssetError>) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        *s = match result {
            Ok(a) => LoadState::Ready(a),
            Err(e) => LoadState::Failed(e.to_string()),
        };
        self.cv.notify_all();
    }

    pub fn state(&self) -> LoadState<T> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Block until finished or `timeout` passes. Returns whether the load has finished.
    pub fn wait(&self, timeout: Option<Duration>) -> bool {
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while matches!(*s, LoadState::Pending) {
            match deadline {
                None => s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner()),
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        return false;
                    }
                    s = self.cv.wait_timeout(s, d - now).unwrap_or_else(|e| e.into_inner()).0;
                }
            }
        }
        true
    }
}

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Pool {
    queue: Mutex<VecDeque<Job>>,
    cv: Condvar,
}

static POOL: LazyLock<Arc<Pool>> = LazyLock::new(|| {
    let pool = Arc::new(Pool { queue: Mutex::new(VecDeque::new()), cv: Condvar::new() });
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    for i in 0..workers {
        let pool = pool.clone();
        // Detached daemon threads: they idle on the condvar and die with the process.
        std::thread::Builder::new()
            .name(format!("pyxora-asset-{i}"))
            .spawn(move || loop {
                let job = {
                    let mut q = pool.queue.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if let Some(j) = q.pop_front() {
                            break j;
                        }
                        q = pool.cv.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                };
                // A panicking decoder must not kill the worker (the handle would stay pending forever).
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            })
            .expect("failed to start an asset worker thread");
    }
    pool
});

fn submit(job: Job) {
    let pool = &*POOL;
    pool.queue.lock().unwrap_or_else(|e| e.into_inner()).push_back(job);
    pool.cv.notify_one();
}

/// De-duplicates in-flight loads: requesting a file that is already loading returns the same
/// handle instead of decoding it twice.
pub struct AsyncLoads<K, T> {
    inflight: Mutex<HashMap<K, Arc<Handle<T>>>>,
}

impl<K, T> Default for AsyncLoads<K, T> {
    fn default() -> Self {
        Self { inflight: Mutex::new(HashMap::new()) }
    }
}

impl<K: Hash + Eq + Clone + Send + 'static, T: Send + Sync + 'static> AsyncLoads<K, T> {
    /// `cached` is checked first (a hit is returned already finished). Otherwise `job` runs on a
    /// worker thread.
    pub fn request(
        self: &Arc<Self>,
        key: K,
        cached: impl FnOnce() -> Option<Arc<T>>,
        job: impl FnOnce() -> Result<Arc<T>, AssetError> + Send + 'static,
    ) -> Arc<Handle<T>> {
        if let Some(asset) = cached() {
            return Handle::ready(asset);
        }
        let handle = {
            let mut map = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(h) = map.get(&key) {
                return h.clone();
            }
            let h = Handle::new(LoadState::Pending);
            map.insert(key.clone(), h.clone());
            h
        };
        let this = self.clone();
        let h = handle.clone();
        submit(Box::new(move || {
            // A panicking decoder becomes a failed load; otherwise the handle would stay pending forever.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                .unwrap_or_else(|_| Err(AssetError::Internal("the loader panicked while decoding".into())));
            // Remove from the in-flight map *before* publishing, so a request that arrives right after
            // completion hits the cache instead of waiting on a finished handle.
            this.inflight.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            h.finish(result);
        }));
        handle
    }

    pub fn in_flight(&self) -> usize {
        self.inflight.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn loads() -> Arc<AsyncLoads<u32, String>> {
        Arc::new(AsyncLoads::default())
    }

    #[test]
    fn job_result_reaches_the_handle() {
        let l = loads();
        let h = l.request(1, || None, || Ok(Arc::new("done".to_owned())));
        assert!(h.wait(Some(Duration::from_secs(5))));
        assert!(matches!(h.state(), LoadState::Ready(a) if *a == "done"));
    }

    #[test]
    fn failures_are_reported_not_lost() {
        let l = loads();
        let h = l.request(1, || None, || Err(AssetError::NotFound("nope.png".into())));
        assert!(h.wait(Some(Duration::from_secs(5))));
        assert!(matches!(h.state(), LoadState::Failed(m) if m.contains("nope.png")));
    }

    #[test]
    fn cache_hits_are_ready_immediately_and_never_run_the_job() {
        let l = loads();
        let ran = Arc::new(AtomicUsize::new(0));
        let r = ran.clone();
        let h = l.request(1, || Some(Arc::new("cached".to_owned())), move || { r.fetch_add(1, Ordering::SeqCst); Ok(Arc::new(String::new())) });
        assert!(matches!(h.state(), LoadState::Ready(a) if *a == "cached"));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(ran.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn concurrent_requests_for_one_key_share_one_job() {
        let l = loads();
        let ran = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let (r, g) = (ran.clone(), gate.clone());
        let first = l.request(7, || None, move || {
            let (m, cv) = &*g;
            let mut open = m.lock().unwrap();
            while !*open { open = cv.wait(open).unwrap(); }
            r.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new("x".to_owned()))
        });
        let second = l.request(7, || None, || panic!("must not start a second job"));
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(l.in_flight(), 1);
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        assert!(first.wait(Some(Duration::from_secs(5))));
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        assert_eq!(l.in_flight(), 0, "finished loads leave the in-flight map");
    }

    #[test]
    fn a_panicking_job_does_not_kill_the_pool() {
        let l = loads();
        let bad = l.request(1, || None, || panic!("decoder bug"));
        assert!(bad.wait(Some(Duration::from_secs(5))), "a panicking job must still finish its handle");
        assert!(matches!(bad.state(), LoadState::Failed(m) if m.contains("panicked")));
        assert_eq!(l.in_flight(), 0, "and leave the in-flight map");
        // the pool must still serve later jobs
        let h = l.request(2, || None, || Ok(Arc::new("alive".to_owned())));
        assert!(h.wait(Some(Duration::from_secs(5))));
        assert!(matches!(h.state(), LoadState::Ready(_)));
    }

    #[test]
    fn wait_times_out_while_pending() {
        let h: Arc<Handle<String>> = Handle::new(LoadState::Pending);
        assert!(!h.wait(Some(Duration::from_millis(30))));
    }
}
