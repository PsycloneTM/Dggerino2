// SPDX-License-Identifier: MIT
//! Ported from `tests/src/OnceFlag.cpp`.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use chat_util::once_flag::OnceFlag;

/// The started, acknowledged and stopped flags, and a thread that sets them in turn.
fn handshake(delay: Duration) -> ([Arc<OnceFlag>; 3], thread::JoinHandle<()>) {
    let flags: [Arc<OnceFlag>; 3] = Default::default();
    let [started, acknowledged, stopped] = flags.clone();
    let worker = thread::spawn(move || {
        started.set();
        acknowledged.wait();
        thread::sleep(delay);
        stopped.set();
    });
    (flags, worker)
}

fn quick(action: impl FnOnce()) {
    let start = Instant::now();
    action();
    assert!(start.elapsed() < Duration::from_millis(10));
}

#[test]
fn basic() {
    let ([started, acknowledged, stopped], worker) = handshake(Duration::from_millis(50));
    started.wait();
    acknowledged.set();
    stopped.wait();
    worker.join().unwrap();
}

#[test]
fn wait_for() {
    let ([started, acknowledged, stopped], worker) = handshake(Duration::from_millis(1000));
    started.wait();
    acknowledged.set();
    let start = Instant::now();
    assert!(stopped.wait_for(Duration::from_millis(2000)));
    assert!(start.elapsed() < Duration::from_millis(2000));
    quick(|| assert!(stopped.wait_for(Duration::from_millis(1000))));
    quick(|| stopped.wait());
    worker.join().unwrap();
}

#[test]
fn wait_for_timeout() {
    let ([started, acknowledged, stopped], worker) = handshake(Duration::from_millis(100));
    started.wait();
    assert!(started.is_set());
    acknowledged.set();
    assert!(acknowledged.is_set());
    assert!(!stopped.wait_for(Duration::from_millis(25)));
    stopped.wait();
    assert!(stopped.is_set());
    worker.join().unwrap();
}

#[test]
fn already_set() {
    let flag = OnceFlag::new();
    flag.set();
    assert!(flag.is_set());
    quick(|| flag.wait());
    quick(|| assert!(flag.wait_for(Duration::ZERO)));
}
