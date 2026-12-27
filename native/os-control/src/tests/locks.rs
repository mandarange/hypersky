//! The locks of std, and every thread knows how many of them it holds itself. Only the tests use them: a call
//! that is made under a lock shows up as what it is then, and not as a test that hangs.
use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::{self, LockResult, PoisonError, WaitTimeoutResult};
use std::time::Duration;

thread_local! {
    static HELD: Cell<usize> = const { Cell::new(0) };
}

/// How many of these locks the current thread holds. What another thread holds does not count.
pub fn held() -> usize {
    HELD.get()
}

/// One lock that is held, as long as this is there.
struct Count;

impl Count {
    fn new() -> Self {
        HELD.set(HELD.get() + 1);
        Self
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        HELD.set(HELD.get() - 1);
    }
}

pub struct Mutex<T>(sync::Mutex<T>);

/// The lock is dropped first, and then it no longer counts.
pub struct MutexGuard<'a, T>(sync::MutexGuard<'a, T>, Count);

impl<T> Mutex<T> {
    pub fn new(value: T) -> Self {
        Self(sync::Mutex::new(value))
    }

    pub fn lock(&self) -> LockResult<MutexGuard<'_, T>> {
        counted(self.0.lock())
    }
}

/// Whether somebody panicked under the lock stays as std says it.
fn counted<T>(guard: LockResult<sync::MutexGuard<'_, T>>) -> LockResult<MutexGuard<'_, T>> {
    match guard {
        Ok(guard) => Ok(MutexGuard(guard, Count::new())),
        Err(poisoned) => {
            let guard = MutexGuard(poisoned.into_inner(), Count::new());
            Err(PoisonError::new(guard))
        }
    }
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

pub struct Condvar(sync::Condvar);

impl Condvar {
    pub fn new() -> Self {
        Self(sync::Condvar::new())
    }

    pub fn notify_all(&self) {
        self.0.notify_all();
    }

    /// Whoever waits does not hold the lock.
    pub fn wait<'a, T>(&self, guard: MutexGuard<'a, T>) -> LockResult<MutexGuard<'a, T>> {
        let MutexGuard(guard, count) = guard;
        drop(count);
        counted(self.0.wait(guard))
    }

    /// The same, for no longer than this.
    pub fn wait_timeout<'a, T>(
        &self,
        guard: MutexGuard<'a, T>,
        time: Duration,
    ) -> LockResult<(MutexGuard<'a, T>, WaitTimeoutResult)> {
        let MutexGuard(guard, count) = guard;
        drop(count);
        match self.0.wait_timeout(guard, time) {
            Ok((guard, result)) => Ok((MutexGuard(guard, Count::new()), result)),
            Err(poisoned) => {
                let (guard, result) = poisoned.into_inner();
                let guard = MutexGuard(guard, Count::new());
                Err(PoisonError::new((guard, result)))
            }
        }
    }
}

#[test]
fn only_the_locks_of_the_same_thread_count() {
    let (one, two) = (Mutex::new(0), Mutex::new(0));
    let (first, second) = (one.lock(), two.lock());
    assert_eq!(held(), 2);
    let elsewhere = std::thread::scope(|scope| scope.spawn(held).join());
    assert!(matches!(elsewhere, Ok(0)));
    drop(first);
    assert_eq!(held(), 1);
    drop(second);
    assert_eq!(held(), 0);

    let changed = Condvar::new();
    let guard = two.lock().unwrap_or_else(PoisonError::into_inner);
    let back = changed.wait_timeout(guard, Duration::ZERO);
    assert_eq!(held(), 1);
    drop(back);
    assert_eq!(held(), 0);
}
