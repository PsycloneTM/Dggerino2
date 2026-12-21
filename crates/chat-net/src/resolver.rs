// SPDX-License-Identifier: MIT
//! IPv4/IPv6-balanced traversal of DNS results.
//!
//! Port of `common/websockets/detail/BalancedResolverResults.*`. The original resolver result
//! preserves the resolver's order within each address family while alternating families when
//! both are available. It starts with IPv6 (despite an old C++ header comment saying IPv4).

use std::net::SocketAddr;

/// One resolved TCP endpoint, retaining the resolver's host and service metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolverEntry {
    /// Resolved address and port.
    pub endpoint: SocketAddr,
    /// Host name originally requested from the resolver.
    pub host_name: String,
    /// Service name or port text originally requested from the resolver.
    pub service_name: String,
}

impl ResolverEntry {
    /// Creates an entry from a resolved endpoint and its original lookup metadata.
    pub fn new(
        endpoint: SocketAddr,
        host_name: impl Into<String>,
        service_name: impl Into<String>,
    ) -> Self {
        Self {
            endpoint,
            host_name: host_name.into(),
            service_name: service_name.into(),
        }
    }
}

/// Iterates resolver entries, alternating IPv6 and IPv4 when both families are available.
///
/// The first result is IPv6 when one exists; otherwise it is IPv4. Within each address family,
/// the original resolver order is preserved. Exhaustion is stable: repeated calls return `None`
/// until [`Self::reset`] is called.
#[derive(Debug, Clone, Default)]
pub struct BalancedResolverResults {
    entries: Vec<ResolverEntry>,
    next_ipv4_index: usize,
    next_ipv6_index: usize,
    next_is_ipv6: bool,
    current_index: Option<usize>,
}

impl BalancedResolverResults {
    /// Creates an iterator from resolver entries.
    pub fn new(entries: Vec<ResolverEntry>) -> Self {
        Self {
            entries,
            next_ipv4_index: 0,
            next_ipv6_index: 0,
            next_is_ipv6: true,
            current_index: None,
        }
    }

    /// The entry most recently returned by [`Self::advance_entry`].
    #[must_use]
    pub fn current_entry(&self) -> Option<&ResolverEntry> {
        self.current_index.and_then(|i| self.entries.get(i))
    }

    /// Advances to and returns the next endpoint, or `None` after exhaustion.
    pub fn advance_entry(&mut self) -> Option<&ResolverEntry> {
        // the arms differ in order, which matters: each `advance_*` consumes an address
        #[allow(clippy::if_same_then_else)]
        let found = if self.next_is_ipv6 {
            self.advance_ipv6() || self.advance_ipv4()
        } else {
            self.advance_ipv4() || self.advance_ipv6()
        };
        if found { self.current_entry() } else { None }
    }

    /// Resets iteration to its initial state.
    pub fn reset(&mut self) {
        self.next_ipv4_index = 0;
        self.next_ipv6_index = 0;
        self.next_is_ipv6 = true;
        self.current_index = None;
    }

    fn advance_ipv4(&mut self) -> bool {
        while let Some(entry) = self.entries.get(self.next_ipv4_index) {
            let index = self.next_ipv4_index;
            self.next_ipv4_index += 1;
            if entry.endpoint.is_ipv4() {
                self.current_index = Some(index);
                self.next_is_ipv6 = true;
                return true;
            }
        }
        false
    }

    fn advance_ipv6(&mut self) -> bool {
        while let Some(entry) = self.entries.get(self.next_ipv6_index) {
            let index = self.next_ipv6_index;
            self.next_ipv6_index += 1;
            if entry.endpoint.is_ipv6() {
                self.current_index = Some(index);
                self.next_is_ipv6 = false;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{BalancedResolverResults, ResolverEntry};
    use std::net::SocketAddr;

    fn v4(last: u8) -> ResolverEntry {
        ResolverEntry::new(
            SocketAddr::from(([10, 10, 10, last], 443)),
            "host.example.com",
            "https",
        )
    }

    fn v6(last: u16) -> ResolverEntry {
        ResolverEntry::new(
            SocketAddr::from(([0x1234, 0x5678, 0x9abc, 0xdef0, 0, 0, 0, last], 443)),
            "host.example.com",
            "https",
        )
    }

    fn check(input: Vec<ResolverEntry>, expected: Vec<ResolverEntry>) {
        let mut results = BalancedResolverResults::new(input);
        assert!(results.current_entry().is_none());
        // The C++ test runs every ordering four times with reset between runs.
        for _ in 0..4 {
            assert!(results.current_entry().is_none());
            for expected_entry in &expected {
                let actual = results.advance_entry().expect("expected another endpoint");
                assert_eq!(actual, expected_entry);
                assert_eq!(results.current_entry(), Some(expected_entry));
            }
            assert!(results.advance_entry().is_none());
            assert_eq!(results.current_entry(), expected.last());
            results.reset();
        }
        assert!(results.current_entry().is_none());
    }

    #[test]
    fn empty_is_stable_and_resettable() {
        let mut results = BalancedResolverResults::default();
        for _ in 0..4 {
            assert!(results.current_entry().is_none());
            assert!(results.advance_entry().is_none());
        }
        results.reset();
        assert!(results.advance_entry().is_none());
    }

    #[test]
    fn single_family_preserves_resolver_order() {
        check(vec![v4(1)], vec![v4(1)]);
        check(vec![v6(1)], vec![v6(1)]);
        check(vec![v4(1), v4(2)], vec![v4(1), v4(2)]);
        check(vec![v6(1), v6(2)], vec![v6(1), v6(2)]);
        check(vec![v4(1), v4(2), v4(3)], vec![v4(1), v4(2), v4(3)]);
        check(vec![v6(1), v6(2), v6(3)], vec![v6(1), v6(2), v6(3)]);
    }

    #[test]
    fn mixed_families_alternate_starting_with_ipv6() {
        check(vec![v6(1), v4(1)], vec![v6(1), v4(1)]);
        check(vec![v4(1), v4(2), v6(1)], vec![v6(1), v4(1), v4(2)]);
        check(vec![v6(1), v6(2), v4(1)], vec![v6(1), v4(1), v6(2)]);
        check(
            vec![v6(1), v6(2), v4(1), v6(3)],
            vec![v6(1), v4(1), v6(2), v6(3)],
        );
        check(
            vec![v4(1), v4(2), v6(1), v6(2)],
            vec![v6(1), v4(1), v6(2), v4(2)],
        );
        check(
            vec![v4(1), v4(2), v6(1), v4(3)],
            vec![v6(1), v4(1), v4(2), v4(3)],
        );
        check(
            vec![v4(1), v4(2), v4(3), v6(1)],
            vec![v6(1), v4(1), v4(2), v4(3)],
        );
        check(
            vec![v6(1), v6(2), v4(1), v6(3)],
            vec![v6(1), v4(1), v6(2), v6(3)],
        );
        check(
            vec![v4(1), v4(2), v4(3), v6(1), v6(2), v6(3)],
            vec![v6(1), v4(1), v6(2), v4(2), v6(3), v4(3)],
        );
    }
}
