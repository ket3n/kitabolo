use std::sync::{MutexGuard, PoisonError};

/// A lock that stays usable after a fault in a request that held it, so that one bad request does not
/// stop all later ones. What it guards are caches and counts that are changed in one step.
#[derive(Debug, Default)]
pub struct Mutex<T>(std::sync::Mutex<T>);

impl<T> Mutex<T> {
    pub fn new(inside: T) -> Self {
        Self(std::sync::Mutex::new(inside))
    }

    pub fn lock(&self) -> MutexGuard<'_, T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn a_fault_does_not_close_the_lock() {
        let count = Mutex::new(1);
        let fault = catch_unwind(AssertUnwindSafe(|| {
            let mut held = count.lock();
            *held += 1;
            panic!("a fault");
        }));
        assert!(fault.is_err());
        assert_eq!(*count.lock(), 2);
    }
}
