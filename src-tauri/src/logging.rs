//! The rotating log file under the app's data directory.

/// Same as `identifier` in tauri.conf.json; names the log directory.
pub(crate) const APP_IDENTIFIER: &str = "com.wumadevs.wumatracker";

pub(crate) fn init_logger() {
    use flexi_logger::{Cleanup, Criterion, FileSpec, Logger, Naming};

    #[cfg(windows)]
    let log_dir = std::env::var_os("APPDATA").map(|d| {
        std::path::PathBuf::from(d)
            .join(APP_IDENTIFIER)
            .join("logs")
    });

    #[cfg(target_os = "macos")]
    let log_dir = std::env::var_os("HOME").map(|d| {
        std::path::PathBuf::from(d)
            .join("Library")
            .join("Logs")
            .join(APP_IDENTIFIER)
    });

    let file_spec = if let Some(dir) = log_dir {
        FileSpec::default()
            .directory(dir)
            .basename("WumaTracker")
            .suffix("log")
    } else {
        FileSpec::default().basename("WumaTracker").suffix("log")
    };

    Logger::try_with_str("info")
        .expect("log level spec error")
        .log_to_file(file_spec)
        .rotate(
            Criterion::Size(5 * 1024 * 1024),
            Naming::Numbers,
            Cleanup::KeepLogFiles(1),
        )
        .duplicate_to_stdout(flexi_logger::Duplicate::Warn)
        .start()
        .expect("logger init failed");
}

/// Lets a repeating warning through at most once per `every`, the same way
/// the collector limits its transient error (5 s).
pub(crate) struct LogLimiter {
    every: std::time::Duration,
    last: Option<std::time::Instant>,
}

impl LogLimiter {
    pub(crate) fn new(every: std::time::Duration) -> Self {
        Self { every, last: None }
    }

    /// True if the caller should log now.
    pub(crate) fn allow(&mut self) -> bool {
        self.allow_at(std::time::Instant::now())
    }

    fn allow_at(&mut self, now: std::time::Instant) -> bool {
        let allowed = self
            .last
            .is_none_or(|last| now.duration_since(last) >= self.every);
        if allowed {
            self.last = Some(now);
        }
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn limiter_allows_once_per_period() {
        let mut limiter = LogLimiter::new(Duration::from_secs(5));
        let start = Instant::now();
        assert!(limiter.allow_at(start));
        assert!(!limiter.allow_at(start + Duration::from_millis(100)));
        assert!(!limiter.allow_at(start + Duration::from_millis(4_999)));
        assert!(limiter.allow_at(start + Duration::from_secs(5)));
        // The period restarts at the last allowed call.
        assert!(!limiter.allow_at(start + Duration::from_secs(9)));
        assert!(limiter.allow_at(start + Duration::from_secs(10)));
    }
}
