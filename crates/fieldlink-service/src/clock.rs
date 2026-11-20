//! The one clock. Every time the service uses comes from here and is bound into its
//! queries, so a simulated clock moves everything at once.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use crate::config::ClockSetting;

/// The system clock, or the system clock moved by an offset that is kept in the
/// `clock` table so that every process agrees on it.
#[derive(Debug, Clone)]
pub struct Clock(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    simulated: bool,
    offset_seconds: AtomicI64,
    /// The wall instant a held clock stopped at, in microseconds since the epoch;
    /// `i64::MIN` when it runs. The offset still moves a held clock.
    held_micros: AtomicI64,
}

/// The only read of the wall clock, cut to the microseconds the database keeps.
fn wall() -> OffsetDateTime {
    let now = OffsetDateTime::now_utc();
    now.replace_nanosecond(now.microsecond() * 1_000)
        .unwrap_or(now)
}

impl Clock {
    /// The system clock.
    pub fn real() -> Self {
        Self(Arc::new(Inner {
            simulated: false,
            offset_seconds: AtomicI64::new(0),
            held_micros: AtomicI64::new(i64::MIN),
        }))
    }

    fn with_offset(offset_seconds: i64) -> Self {
        Self(Arc::new(Inner {
            simulated: true,
            offset_seconds: AtomicI64::new(offset_seconds),
            held_micros: AtomicI64::new(i64::MIN),
        }))
    }

    /// The clock of `setting`. A simulated clock continues from the stored offset,
    /// or starts at the configured instant when none is stored.
    pub async fn start(setting: ClockSetting, pool: &PgPool) -> Result<Self, sqlx::Error> {
        let ClockSetting::Simulated(at) = setting else {
            return Ok(Self::real());
        };
        let stored: Option<i64> = sqlx::query_scalar("SELECT offset_seconds FROM clock")
            .fetch_optional(pool)
            .await?;
        let clock = Self::with_offset(stored.unwrap_or(0));
        if stored.is_none() {
            clock.set(pool, at).await?;
        }
        Ok(clock)
    }

    /// Whether the clock is simulated.
    pub fn is_simulated(&self) -> bool {
        self.0.simulated
    }

    /// Now.
    pub fn now(&self) -> OffsetDateTime {
        self.base() + Duration::seconds(self.0.offset_seconds.load(Ordering::Relaxed))
    }

    /// The wall, or where a held clock stopped it.
    fn base(&self) -> OffsetDateTime {
        let held = self.0.held_micros.load(Ordering::Relaxed);
        if held == i64::MIN {
            return wall();
        }
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(held) * 1_000)
            .unwrap_or_else(|_| wall())
    }

    /// Stops a simulated clock of this process where it is, until [`Clock::run`]; only
    /// setting or advancing it moves it then. A test compares an instant the service
    /// wrote, or a wait it counted, with the clock's.
    pub fn hold(&self) {
        if self.0.simulated {
            let micros = i64::try_from(wall().unix_timestamp_nanos() / 1_000).unwrap_or(i64::MIN);
            self.0.held_micros.store(micros, Ordering::Relaxed);
        }
    }

    /// Lets a held clock run again from the wall.
    pub fn run(&self) {
        self.0.held_micros.store(i64::MIN, Ordering::Relaxed);
    }

    /// Moves a simulated clock to `now`.
    pub async fn set(&self, pool: &PgPool, now: OffsetDateTime) -> Result<(), sqlx::Error> {
        // Rounded up to the second, so that the clock never shows a time before `now`.
        let ahead = now - self.base();
        let whole = ahead.whole_seconds();
        let seconds = if ahead.subsec_nanoseconds() > 0 {
            whole + 1
        } else {
            whole
        };
        self.store(pool, seconds).await
    }

    /// Moves a simulated clock forward by `by`.
    pub async fn advance(&self, pool: &PgPool, by: Duration) -> Result<(), sqlx::Error> {
        let offset = self.0.offset_seconds.load(Ordering::Relaxed);
        self.store(pool, offset.saturating_add(by.whole_seconds()))
            .await
    }

    /// Reads the stored offset again; another process may have moved the clock.
    pub async fn refresh(&self, pool: &PgPool) -> Result<(), sqlx::Error> {
        if self.0.simulated {
            let stored: Option<i64> = sqlx::query_scalar("SELECT offset_seconds FROM clock")
                .fetch_optional(pool)
                .await?;
            if let Some(offset) = stored {
                self.0.offset_seconds.store(offset, Ordering::Relaxed);
            }
        }
        Ok(())
    }

    async fn store(&self, pool: &PgPool, offset_seconds: i64) -> Result<(), sqlx::Error> {
        if !self.0.simulated {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO clock (id, offset_seconds) VALUES (true, $1)
             ON CONFLICT (id) DO UPDATE SET offset_seconds = EXCLUDED.offset_seconds",
        )
        .bind(offset_seconds)
        .execute(pool)
        .await?;
        self.0
            .offset_seconds
            .store(offset_seconds, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_clock_reads_the_wall_and_an_offset_moves_it() {
        let real = Clock::real();
        assert!(!real.is_simulated());
        assert!((real.now() - OffsetDateTime::now_utc()).abs() < Duration::seconds(2));
        let moved = Clock::with_offset(86_400);
        assert!(moved.is_simulated());
        let ahead = moved.now() - real.now();
        assert!((ahead - Duration::days(1)).abs() < Duration::seconds(2));
        assert_eq!(moved.now().nanosecond() % 1_000, 0);
    }

    #[test]
    fn a_held_clock_stands_still_and_a_real_one_cannot_be_held() {
        let simulated = Clock::with_offset(0);
        simulated.hold();
        let first = simulated.now();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(simulated.now(), first);
        // Its offset still moves it, and only that.
        simulated.0.offset_seconds.store(4, Ordering::Relaxed);
        assert_eq!(simulated.now(), first + Duration::seconds(4));
        simulated.0.offset_seconds.store(0, Ordering::Relaxed);
        simulated.run();
        assert!(simulated.now() > first);
        let real = Clock::real();
        real.hold();
        let first = real.now();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(real.now() > first);
    }
}
