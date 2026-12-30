//! Cheap self-measurement (WUMA-143). Every 60 s one `metrics ...` info line
//! goes to the log: what the process costs, how long the read loop's polls
//! take and how many peers are connected. The latest snapshot is also appended
//! to the driver doctor report, so a support request can come with numbers.
//!
//! The counters are process-wide atomics: the read loop and the peer table
//! write them without a lock, an allocation or a log call.

use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_secs(60);

/// Read-loop polls, written by `collector::collection_loop`.
pub(crate) static POLLS: PollStats = PollStats::new();

static PEERS_LOCAL: AtomicUsize = AtomicUsize::new(0);
static PEERS_EXTERNAL: AtomicUsize = AtomicUsize::new(0);
static RELAY_CONNECTS: AtomicU64 = AtomicU64::new(0);
static LATEST: Mutex<Option<Snapshot>> = Mutex::new(None);

/// How one backend poll ended, as far as the collector can tell.
#[derive(Clone, Copy)]
pub(crate) enum PollOutcome {
    Ok,
    /// `NativeError::PointerChainError`: the driver (or the macOS chain
    /// walker) reached the game but could not resolve the position yet.
    Unresolved,
    /// Any other error, including the one poll that reports the game is gone.
    Failed,
}

pub(crate) struct PollStats {
    count: AtomicU64,
    total_nanos: AtomicU64,
    max_nanos: AtomicU64,
    max_ever_nanos: AtomicU64,
    unresolved: AtomicU64,
    failed: AtomicU64,
}

/// The polls of one interval, taken out of `PollStats`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PollInterval {
    pub count: u64,
    pub total_nanos: u64,
    pub max_nanos: u64,
    pub unresolved: u64,
    pub failed: u64,
}

impl PollStats {
    pub(crate) const fn new() -> Self {
        Self {
            count: AtomicU64::new(0),
            total_nanos: AtomicU64::new(0),
            max_nanos: AtomicU64::new(0),
            max_ever_nanos: AtomicU64::new(0),
            unresolved: AtomicU64::new(0),
            failed: AtomicU64::new(0),
        }
    }

    /// Hot path: called once per poll (10 per second).
    pub(crate) fn record(&self, took: Duration, outcome: PollOutcome) {
        let nanos = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
        self.count.fetch_add(1, Relaxed);
        self.total_nanos.fetch_add(nanos, Relaxed);
        self.max_nanos.fetch_max(nanos, Relaxed);
        self.max_ever_nanos.fetch_max(nanos, Relaxed);
        match outcome {
            PollOutcome::Ok => {}
            PollOutcome::Unresolved => {
                self.unresolved.fetch_add(1, Relaxed);
            }
            PollOutcome::Failed => {
                self.failed.fetch_add(1, Relaxed);
            }
        }
    }

    /// Returns the interval's numbers and starts the next interval. A poll
    /// that lands between two of the swaps is split across two intervals,
    /// which is fine for a once-a-minute line.
    fn take_interval(&self) -> PollInterval {
        PollInterval {
            count: self.count.swap(0, Relaxed),
            total_nanos: self.total_nanos.swap(0, Relaxed),
            max_nanos: self.max_nanos.swap(0, Relaxed),
            unresolved: self.unresolved.swap(0, Relaxed),
            failed: self.failed.swap(0, Relaxed),
        }
    }

    /// The slowest poll since the app started, in microseconds.
    fn max_ever_us(&self) -> u64 {
        self.max_ever_nanos.load(Relaxed) / 1_000
    }
}

/// Raw process counters from the OS (`platform/windows/process_stats.rs`).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProcessSample {
    /// Kernel + user CPU time since process start, in 100 ns units.
    pub cpu_100ns: u64,
    pub working_set: u64,
    pub private_bytes: u64,
    pub handles: u32,
}

fn process_sample() -> Option<ProcessSample> {
    #[cfg(windows)]
    {
        crate::platform::windows::process_stats::sample()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The peer table's current size, published by `PeerManager` on every change.
pub(crate) fn set_peer_counts(local: usize, external: usize) {
    PEERS_LOCAL.store(local, Relaxed);
    PEERS_EXTERNAL.store(external, Relaxed);
}

/// One more successful connect (first or re-) to the external relay.
pub(crate) fn relay_connected() {
    RELAY_CONNECTS.fetch_add(1, Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub uptime_secs: u64,
    /// CPU time used in the interval as a percentage of one core. `None`
    /// where the OS numbers are not available (non-Windows).
    pub cpu_percent: Option<f64>,
    pub process: Option<ProcessSample>,
    pub polls: u64,
    pub poll_avg_us: u64,
    pub poll_max_us: u64,
    pub poll_unresolved: u64,
    pub poll_failed: u64,
    pub peers_local: usize,
    pub peers_external: usize,
    pub relay_connects: u64,
}

/// CPU time between two samples as a percentage of one core over `elapsed`.
fn cpu_percent(prev_100ns: u64, now_100ns: u64, elapsed: Duration) -> f64 {
    let elapsed_100ns = elapsed.as_nanos() as f64 / 100.0;
    if elapsed_100ns <= 0.0 {
        return 0.0;
    }
    now_100ns.saturating_sub(prev_100ns) as f64 * 100.0 / elapsed_100ns
}

struct Peers {
    local: usize,
    external: usize,
    relay_connects: u64,
}

fn build_snapshot(
    uptime: Duration,
    elapsed: Duration,
    prev: Option<ProcessSample>,
    now: Option<ProcessSample>,
    polls: PollInterval,
    peers: Peers,
) -> Snapshot {
    Snapshot {
        uptime_secs: uptime.as_secs(),
        cpu_percent: match (prev, now) {
            (Some(prev), Some(now)) => Some(cpu_percent(prev.cpu_100ns, now.cpu_100ns, elapsed)),
            _ => None,
        },
        process: now,
        polls: polls.count,
        poll_avg_us: polls
            .total_nanos
            .checked_div(polls.count)
            .map_or(0, |avg| avg / 1_000),
        poll_max_us: polls.max_nanos / 1_000,
        poll_unresolved: polls.unresolved,
        poll_failed: polls.failed,
        peers_local: peers.local,
        peers_external: peers.external,
        relay_connects: peers.relay_connects,
    }
}

fn megabytes(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// The log line. Support greps `metrics ` and the `key=` names.
impl fmt::Display for Snapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "metrics uptime={}s", self.uptime_secs)?;
        match self.cpu_percent {
            Some(cpu) => write!(f, " cpu={:.1}%", cpu)?,
            None => write!(f, " cpu=n/a")?,
        }
        match self.process {
            Some(p) => write!(
                f,
                " ws={:.1}MB private={:.1}MB handles={}",
                megabytes(p.working_set),
                megabytes(p.private_bytes),
                p.handles
            )?,
            None => write!(f, " ws=n/a private=n/a handles=n/a")?,
        }
        write!(
            f,
            " polls={} poll_avg={}us poll_max={}us poll_unresolved={} poll_failed={} \
             peers_local={} peers_ext={} relay_connects={}",
            self.polls,
            self.poll_avg_us,
            self.poll_max_us,
            self.poll_unresolved,
            self.poll_failed,
            self.peers_local,
            self.peers_external,
            self.relay_connects
        )
    }
}

/// Starts the 60 s reporter. Call once, from app setup, on the tokio runtime.
pub(crate) fn spawn_reporter() {
    let started = Instant::now();
    tokio::spawn(async move {
        let mut prev_at = started;
        let mut prev = process_sample();
        let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + INTERVAL, INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let now_at = Instant::now();
            let now = process_sample();
            let snapshot = build_snapshot(
                now_at.duration_since(started),
                now_at.duration_since(prev_at),
                prev,
                now,
                POLLS.take_interval(),
                Peers {
                    local: PEERS_LOCAL.load(Relaxed),
                    external: PEERS_EXTERNAL.load(Relaxed),
                    relay_connects: RELAY_CONNECTS.load(Relaxed),
                },
            );
            log::info!("{}", snapshot);
            *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(snapshot);
            prev_at = now_at;
            prev = now;
        }
    });
}

/// The block the driver doctor appends to its report text.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn report_section() -> String {
    let latest = *LATEST.lock().unwrap_or_else(|e| e.into_inner());
    render_report_section(latest, POLLS.max_ever_us())
}

fn render_report_section(latest: Option<Snapshot>, poll_max_ever_us: u64) -> String {
    let mut out = String::from("\n실행 지표:\n");
    match latest {
        Some(snapshot) => out.push_str(&format!("- {}\n", snapshot)),
        None => out.push_str("- 아직 없음 (시작 후 60초마다 기록)\n"),
    }
    out.push_str(&format!("- poll_max_ever={}us\n", poll_max_ever_us));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn sample(cpu_100ns: u64) -> ProcessSample {
        ProcessSample {
            cpu_100ns,
            working_set: 48 * MB + MB / 5,
            private_bytes: 31 * MB,
            handles: 412,
        }
    }

    fn peers() -> Peers {
        Peers {
            local: 1,
            external: 0,
            relay_connects: 1,
        }
    }

    #[test]
    fn cpu_percent_is_share_of_one_core() {
        let minute = Duration::from_secs(60);
        // 0.24 s of CPU in 60 s.
        assert!((cpu_percent(0, 2_400_000, minute) - 0.4).abs() < 1e-9);
        // A full core, and two cores' worth.
        assert!((cpu_percent(1_000, 600_001_000, minute) - 100.0).abs() < 1e-9);
        assert!((cpu_percent(0, 1_200_000_000, minute) - 200.0).abs() < 1e-9);
        // A counter that went backwards and an empty interval are 0, not NaN.
        assert_eq!(cpu_percent(10, 5, minute), 0.0);
        assert_eq!(cpu_percent(0, 10, Duration::ZERO), 0.0);
    }

    #[test]
    fn poll_stats_interval_and_max_ever() {
        let stats = PollStats::new();
        stats.record(Duration::from_micros(60), PollOutcome::Ok);
        stats.record(Duration::from_micros(110), PollOutcome::Unresolved);
        stats.record(Duration::from_micros(310), PollOutcome::Failed);
        assert_eq!(
            stats.take_interval(),
            PollInterval {
                count: 3,
                total_nanos: 480_000,
                max_nanos: 310_000,
                unresolved: 1,
                failed: 1,
            }
        );

        // The interval starts over; the all-time maximum does not.
        stats.record(Duration::from_micros(20), PollOutcome::Ok);
        let second = stats.take_interval();
        assert_eq!((second.count, second.max_nanos), (1, 20_000));
        assert_eq!(stats.take_interval(), PollInterval::default());
        assert_eq!(stats.max_ever_us(), 310);
    }

    #[test]
    fn snapshot_line_format() {
        let polls = PollInterval {
            count: 600,
            total_nanos: 600 * 85_000,
            max_nanos: 310_000,
            unresolved: 0,
            failed: 2,
        };
        let snapshot = build_snapshot(
            Duration::from_secs(3600),
            Duration::from_secs(60),
            Some(sample(0)),
            Some(sample(2_400_000)),
            polls,
            peers(),
        );
        assert_eq!(
            snapshot.to_string(),
            "metrics uptime=3600s cpu=0.4% ws=48.2MB private=31.0MB handles=412 polls=600 \
             poll_avg=85us poll_max=310us poll_unresolved=0 poll_failed=2 peers_local=1 \
             peers_ext=0 relay_connects=1"
        );
    }

    /// No process numbers (non-Windows) and no polls (not attached).
    #[test]
    fn snapshot_line_without_process_or_polls() {
        let snapshot = build_snapshot(
            Duration::from_secs(60),
            Duration::from_secs(60),
            None,
            None,
            PollInterval::default(),
            Peers {
                local: 0,
                external: 2,
                relay_connects: 0,
            },
        );
        assert_eq!(
            snapshot.to_string(),
            "metrics uptime=60s cpu=n/a ws=n/a private=n/a handles=n/a polls=0 poll_avg=0us \
             poll_max=0us poll_unresolved=0 poll_failed=0 peers_local=0 peers_ext=2 \
             relay_connects=0"
        );
    }

    /// A slow poll (a driver pattern scan) shows as milliseconds' worth of us.
    #[test]
    fn slow_poll_is_visible_in_max() {
        let stats = PollStats::new();
        for _ in 0..9 {
            stats.record(Duration::from_micros(80), PollOutcome::Ok);
        }
        stats.record(Duration::from_millis(12), PollOutcome::Unresolved);
        let snapshot = build_snapshot(
            Duration::from_secs(60),
            Duration::from_secs(60),
            None,
            None,
            stats.take_interval(),
            peers(),
        );
        assert_eq!(snapshot.poll_max_us, 12_000);
        assert_eq!(snapshot.poll_avg_us, 1_272);
        assert_eq!(snapshot.poll_unresolved, 1);
    }

    #[test]
    fn report_section_text() {
        assert_eq!(
            render_report_section(None, 0),
            "\n실행 지표:\n- 아직 없음 (시작 후 60초마다 기록)\n- poll_max_ever=0us\n"
        );
        let snapshot = build_snapshot(
            Duration::from_secs(120),
            Duration::from_secs(60),
            None,
            None,
            PollInterval::default(),
            peers(),
        );
        assert_eq!(
            render_report_section(Some(snapshot), 12_000),
            format!("\n실행 지표:\n- {}\n- poll_max_ever=12000us\n", snapshot)
        );
    }
}
