//! Opaque ID generation. In-memory IDs only need uniqueness within the
//! process; production rows use Postgres `gen_random_uuid()` (see
//! migrations). Format: `<prefix>_<counter><nanos>` hex.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn new_id(prefix: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("{prefix}_{n:08x}{nanos:016x}")
}
