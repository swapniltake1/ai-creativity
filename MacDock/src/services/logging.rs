use std::path::PathBuf;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::fmt;
use tracing_subscriber::EnvFilter;

/// Returns `%LOCALAPPDATA%\MacDock\logs`.
pub fn log_directory() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("MacDock")
        .join("logs")
}

/// Initializes structured daily-rolling file logging without spawning excessive overhead.
/// Returns a guard that must live for the duration of `main`.
pub fn init_logging() -> Option<WorkerGuard> {
    let dir = log_directory();
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }

    let file_appender = tracing_appender::rolling::daily(&dir, "macdock.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("macdock=info,warn"));

    let _ = fmt()
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(true)
        .with_thread_ids(false)
        .try_init();

    tracing::info!("MacDock logging initialized at {}", dir.display());
    Some(guard)
}
