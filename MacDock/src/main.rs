#![windows_subsystem = "windows"]

use macdock::core::application::{self, notify_existing_instance, SingleInstanceGuard};
use macdock::services::{logging, recovery};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    // Emergency recovery CLI: can always run even if another instance is hung.
    if args.iter().any(|a| a == "--restore-taskbar") {
        let _guard = logging::init_logging();
        recovery::restore_taskbar_safely();
        notify_existing_instance("restore");
        return;
    }

    if args.iter().any(|a| a == "--quit") {
        let _ = notify_existing_instance("quit");
        return;
    }

    let _log_guard = logging::init_logging();
    let open_settings = args.iter().any(|a| a == "--settings");
    let is_startup = args.iter().any(|a| a == "--startup");

    // Single-instance enforcement.
    let _instance = match SingleInstanceGuard::acquire() {
        Ok(guard) => guard,
        Err(()) => {
            tracing::info!("Another MacDock instance is already running");
            if open_settings {
                notify_existing_instance("settings");
            }
            return;
        }
    };

    let code = application::run(open_settings, is_startup);
    if code != 0 {
        std::process::exit(code);
    }
}
