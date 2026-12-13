//! 時刻の入口。アプリの中で現在時刻を読むのはここだけにする。
//!
//! `std::time::SystemTime::now` と `std::time::Instant` は clippy.toml で禁止している。
//! 時刻が要る処理は [`Clock`] を引数で受け取り、テストでは [`FixedClock`] を渡す。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 現在時刻を返す。
pub trait Clock {
    /// UTC の現在時刻(UNIX 時刻からの経過)。
    fn now_utc(&self) -> Duration;

    /// 眠っている間も進む単調時計(04 §6)。
    fn monotonic(&self) -> Duration;
}

/// 実機の時計。単調時計は OS ごとの実装に差し替える(Windows: `QueryInterruptTime`、
/// Android: `SystemClock.elapsedRealtime()`)。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    #[expect(
        clippy::disallowed_methods,
        reason = "時刻を読む唯一の場所。ほかのコードは Clock を経由する"
    )]
    fn now_utc(&self) -> Duration {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
    }

    fn monotonic(&self) -> Duration {
        // 実装は platform 層の仕事。ここでは UTC を返す仮置き。
        self.now_utc()
    }
}

/// テスト用の固定時計。
#[derive(Debug, Clone, Copy)]
pub struct FixedClock {
    /// 返す時刻。
    pub at: Duration,
}

impl Clock for FixedClock {
    fn now_utc(&self) -> Duration {
        self.at
    }

    fn monotonic(&self) -> Duration {
        self.at
    }
}

/// 期限を過ぎたかどうか。時刻は引数で受け取る。
#[must_use]
pub fn is_overdue(clock: &impl Clock, due: Duration) -> bool {
    clock.now_utc() > due
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// 期限を過ぎたかどうかは「今」と「期限」の大小だけで決まる。
        #[test]
        fn overdue_iff_now_after_due(now in 0u64..u64::MAX / 2, due in 0u64..u64::MAX / 2) {
            let clock = FixedClock { at: Duration::from_secs(now) };
            prop_assert_eq!(is_overdue(&clock, Duration::from_secs(due)), now > due);
        }
    }

    #[test]
    fn system_clock_reads_real_time() {
        // 2020-01-01T00:00:00Z より後であること
        let now = SystemClock.now_utc();
        assert!(now > Duration::from_hours(438_288));
        assert!(SystemClock.monotonic() > Duration::ZERO);
    }

    #[test]
    fn fixed_clock_returns_given_time() {
        let clock = FixedClock {
            at: Duration::from_secs(42),
        };
        assert_eq!(clock.monotonic(), Duration::from_secs(42));
    }

    #[test]
    fn fixed_clock_decides_overdue() {
        let clock = FixedClock {
            at: Duration::from_secs(100),
        };
        assert!(is_overdue(&clock, Duration::from_secs(99)));
        assert!(!is_overdue(&clock, Duration::from_secs(100)));
    }
}
