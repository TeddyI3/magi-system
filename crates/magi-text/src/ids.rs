//! Identifiers that are hard to guess, without external dependencies.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 16 unpredictable hexadecimal digits: SipHash with the system's random keys
/// (`RandomState`) applied to a counter, the time and the pid. It is not for
/// cryptography: it keeps a text or another user from guessing the value.
pub fn random_hex() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    format!("{:016x}", h.finish())
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_differ() {
        let a = super::random_hex();
        let b = super::random_hex();
        assert_eq!(a.len(), 16);
        assert_ne!(a, b);
    }
}
