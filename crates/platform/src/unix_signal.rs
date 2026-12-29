// SPDX-License-Identifier: MIT
//! Signal delivery outside the async-signal-safe handler, ported from
//! `src/util/UnixSignalHandler.cpp` and `src/RunGui.cpp`.

#[cfg(unix)]
pub use signal_hook::consts::{SIGINT, SIGTERM};

/// Owns a signal listener. Dropping it wakes and joins its worker.
pub struct Registration {
    #[cfg(unix)]
    handle: signal_hook::iterator::Handle,
    #[cfg(unix)]
    worker: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl Drop for Registration {
    fn drop(&mut self) {
        self.handle.close();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Registers `signal` and calls `callback` for each delivery, until dropped.
/// The callback runs on a worker thread; GUI work must be dispatched to the UI thread.
#[must_use]
pub fn register(signal: i32, callback: impl Fn() + Send + 'static) -> Option<Registration> {
    #[cfg(unix)]
    {
        let mut signals = signal_hook::iterator::Signals::new([signal])
            .inspect_err(|error| tracing::warn!(%error, signal, "could not register signal"))
            .ok()?;
        let handle = signals.handle();
        let worker = std::thread::Builder::new()
            .name(format!("unix-signal-{signal}"))
            .spawn(move || {
                for _ in signals.forever() {
                    callback();
                }
            })
            .inspect_err(|error| tracing::warn!(%error, signal, "could not start signal listener"))
            .ok()?;
        Some(Registration {
            handle,
            worker: Some(worker),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = (signal, callback);
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn repeated_delivery_and_idle_drop() {
        let (send, receive) = std::sync::mpsc::channel();
        let listener = super::register(signal_hook::consts::SIGUSR1, move || {
            let _ = send.send(());
        })
        .unwrap();
        for _ in 0..2 {
            signal_hook::low_level::raise(signal_hook::consts::SIGUSR1).unwrap();
            receive
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        }
        drop(listener);
        assert!(
            receive
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_err()
        );
    }
}
