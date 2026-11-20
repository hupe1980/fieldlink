//! The framework's sample: which submitted jobs a person is asked to look at.
//!
//! Keyed by a secret of the deployment, so that a firm cannot compute which of its
//! jobs will be looked at, and deterministic, so that the pick can be explained.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// The largest share a framework may sample, in percent.
pub const MAX_PERCENT: u8 = 20;

/// Whether the sample of `percent` (0–20) picks `job_id` under `key`.
pub fn picked(key: &[u8], job_id: &str, percent: u8) -> bool {
    if percent == 0 {
        return false;
    }
    let Ok(mut mac) = <Hmac<Sha256> as KeyInit>::new_from_slice(key) else {
        return false;
    };
    mac.update(job_id.as_bytes());
    let tag = mac.finalize().into_bytes();
    let first = u32::from_be_bytes([tag[0], tag[1], tag[2], tag[3]]);
    first % 10_000 < u32::from(percent.min(MAX_PERCENT)) * 100
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UUID v7 ids as the service makes them: a millisecond time, then random bits,
    /// here from a fixed sequence.
    fn ids(count: usize) -> Vec<String> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        (0..count)
            .map(|index| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let millis = 0x0193_5f00_0000_u64 + index as u64;
                format!(
                    "{:08x}-{:04x}-7{:03x}-{:04x}-{:012x}",
                    millis >> 16,
                    millis & 0xffff,
                    state & 0xfff,
                    0x8000 | ((state >> 12) & 0x3fff),
                    (state >> 26) & 0xffff_ffff_ffff
                )
            })
            .collect()
    }

    fn share(key: &[u8], ids: &[String], percent: u8) -> (Vec<bool>, usize) {
        let picks: Vec<bool> = ids.iter().map(|id| picked(key, id, percent)).collect();
        let count = picks.iter().filter(|p| **p).count();
        (picks, count)
    }

    #[test]
    fn the_same_key_picks_the_same_jobs_and_another_key_others() {
        let ids = ids(10_000);
        let key = [7_u8; 32];
        let (first, _) = share(&key, &ids, 5);
        let (second, _) = share(&key, &ids, 5);
        assert_eq!(first, second);
        let (other, _) = share(&[8_u8; 32], &ids, 5);
        assert_ne!(first, other);
    }

    #[test]
    fn over_ten_thousand_ids_the_share_lies_within_one_point() {
        let ids = ids(10_000);
        for key in [[7_u8; 32], [8_u8; 32]] {
            for percent in [5_u8, 20] {
                let (_, count) = share(&key, &ids, percent);
                let target = usize::from(percent) * 100;
                assert!(count.abs_diff(target) <= 100, "{percent} %: {count}");
            }
        }
    }

    #[test]
    fn nothing_is_picked_at_zero_and_never_more_than_twenty_percent() {
        let ids = ids(2_000);
        assert_eq!(share(&[7; 32], &ids, 0).1, 0);
        assert_eq!(share(&[7; 32], &ids, 100).1, share(&[7; 32], &ids, 20).1);
    }
}
