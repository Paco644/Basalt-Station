use std::sync::{Mutex, MutexGuard};

/// Lock a critical shared state value without panicking on poisoning.
pub fn lock<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>, String> {
    mutex
        .lock()
        .map_err(|error| format!("shared state lock failed: {error}"))
}

/// Recover a best-effort cache/log lock. Critical state uses `lock` instead.
pub fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            eprintln!("recovering poisoned best-effort lock: {poisoned}");
            poisoned.into_inner()
        }
    }
}
