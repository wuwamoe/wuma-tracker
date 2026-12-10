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
