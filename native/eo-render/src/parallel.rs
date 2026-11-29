//! Single-thread fallback for wasm32-unknown-unknown.
//! On native these are direct re-exports of std.
//! On wasm scope runs sequentially, available_parallelism is 1,
//! and Instant reports zero elapsed (timing only).

#[cfg(not(target_arch = "wasm32"))]
pub use std::thread::available_parallelism;

#[cfg(target_arch = "wasm32")]
pub fn available_parallelism() -> std::io::Result<std::num::NonZeroUsize> {
    Ok(std::num::NonZeroUsize::new(1).unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;

#[cfg(target_arch = "wasm32")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant;

#[cfg(target_arch = "wasm32")]
impl Instant {
    pub fn now() -> Self { Self }
    pub fn elapsed(&self) -> std::time::Duration { std::time::Duration::ZERO }
    pub fn duration_since(&self, _earlier: Self) -> std::time::Duration { std::time::Duration::ZERO }
    pub fn checked_duration_since(&self, _earlier: Self) -> Option<std::time::Duration> { Some(std::time::Duration::ZERO) }
}

#[cfg(not(target_arch = "wasm32"))]
pub use std::thread::scope;

#[cfg(target_arch = "wasm32")]
pub fn scope<'env, F, R>(f: F) -> R where F: FnOnce(&Scope<'env>) -> R {
    let scope = Scope { _marker: std::marker::PhantomData };
    f(&scope)
}

#[cfg(target_arch = "wasm32")]
pub struct Scope<'env> { _marker: std::marker::PhantomData<&'env ()> }

#[cfg(target_arch = "wasm32")]
impl<'env> Scope<'env> {
    pub fn spawn<F, T>(&self, f: F) -> ScopedJoinHandle<T> where F: FnOnce() -> T + Send + 'env, T: Send + 'env {
        ScopedJoinHandle { result: Some(f()) }
    }
}

#[cfg(target_arch = "wasm32")]
pub struct ScopedJoinHandle<T> { result: Option<T> }

#[cfg(target_arch = "wasm32")]
impl<T> ScopedJoinHandle<T> {
    pub fn join(self) -> Result<T, Box<dyn std::any::Any + Send + 'static>> { Ok(self.result.unwrap()) }
    pub fn is_finished(&self) -> bool { true }
}
