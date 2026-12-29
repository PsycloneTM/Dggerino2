//! Unix signal delivery outside the async-signal-safe handler.

use std::thread::JoinHandle;

/// Registers `signal` and calls `callback` when it is delivered.
#[must_use]
pub fn register(signal: i32, callback: impl Fn() + Send + 'static) -> Option<JoinHandle<()>> {
    #[cfg(unix)]
    {
        let mut signals = signal_hook::iterator::Signals::new([signal]).ok()?;
        return std::thread::Builder::new()
            .name(format!("unix-signal-{signal}"))
            .spawn(move || {
                if signals.forever().next().is_some() {
                    callback();
                }
            })
            .ok();
    }
    #[cfg(not(unix))]
    {
        let _ = (signal, callback);
        None
    }
}
