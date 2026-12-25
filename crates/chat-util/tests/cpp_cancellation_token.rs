// SPDX-License-Identifier: MIT
//! Ported from `tests/src/CancellationToken.cpp`.

//! A C++ move is a Rust move; where the test looks at the moved-from token, `take` stands in.

use chat_util::cancellation::{CancellationToken, ScopedCancellationToken};

#[test]
fn ctor() {
    for token in [CancellationToken::default(), CancellationToken::new(true)] {
        assert!(token.is_cancelled());
        token.cancel();
        assert!(token.is_cancelled());
    }
    let token = CancellationToken::new(false);
    assert!(!token.is_cancelled());
    token.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn move_ctor() {
    let mut token = CancellationToken::new(false);
    let token2 = std::mem::take(&mut token);
    assert!(token.is_cancelled());
    assert!(!token2.is_cancelled());
    token.cancel();
    assert!(!token2.is_cancelled());
    token2.cancel();
    assert!(token2.is_cancelled());
}

#[test]
fn move_assign() {
    let mut token = CancellationToken::new(false);
    let mut token2 = CancellationToken::default();
    assert!(token2.is_cancelled());
    token2 = std::mem::take(&mut token);
    assert!(token.is_cancelled());
    assert!(!token2.is_cancelled());
    token.cancel();
    assert!(!token2.is_cancelled());
    token2.cancel();
    assert!(token2.is_cancelled());
}

#[test]
fn copy_ctor() {
    let token = CancellationToken::new(false);
    let token2 = token.clone();
    assert!(!token2.is_cancelled());
    token2.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn copy_assign() {
    let token = CancellationToken::new(false);
    let mut token2 = CancellationToken::default();
    assert!(token2.is_cancelled());
    token2.clone_from(&token);
    assert!(!token2.is_cancelled());
    token2.cancel();
    assert!(token.is_cancelled());
}

#[test]
fn dtor() {
    let token = CancellationToken::new(false);
    drop(token.clone());
    assert!(!token.is_cancelled());
}

#[test]
fn scoped_move_cancel_ctor() {
    let mut token = CancellationToken::new(false);
    let _scoped = ScopedCancellationToken::new(std::mem::take(&mut token));
    assert!(token.is_cancelled());
}

#[test]
fn scoped_copy_cancel_ctor() {
    let token = CancellationToken::new(false);
    {
        let _scoped = ScopedCancellationToken::new(token.clone());
        assert!(!token.is_cancelled());
    }
    assert!(token.is_cancelled());
}

#[test]
fn scoped_move_ctor() {
    let token = CancellationToken::new(false);
    let scoped = ScopedCancellationToken::new(token.clone());
    {
        let _inner = scoped;
        assert!(!token.is_cancelled());
    }
    assert!(token.is_cancelled());
}

#[test]
fn scoped_move_assign() {
    let token = CancellationToken::new(false);
    let token2 = CancellationToken::new(false);
    let scoped = ScopedCancellationToken::new(token.clone());
    {
        let mut inner = ScopedCancellationToken::new(token2.clone());
        assert!(!token2.is_cancelled());
        // assigning drops what `inner` held
        std::mem::drop(std::mem::replace(&mut inner, scoped));
        assert!(!token.is_cancelled());
        assert!(token2.is_cancelled());
    }
    assert!(token.is_cancelled());
}

#[test]
fn scoped_copy_assign() {
    let token = CancellationToken::new(false);
    let token2 = CancellationToken::new(false);
    {
        let mut scoped = ScopedCancellationToken::new(token.clone());
        scoped.set(token2.clone());
        assert!(!token2.is_cancelled());
        assert!(token.is_cancelled());
    }
    assert!(token2.is_cancelled());
}
