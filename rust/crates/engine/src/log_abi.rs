//! Game log levels routed through the application's single subscriber.
use crate::logging::LogLevel;

pub fn log_message(level: LogLevel, message: &str) {
    match level {
        LogLevel::User | LogLevel::Error => log::error!("{message}"),
        LogLevel::Warning => log::warn!("{message}"),
        LogLevel::Info => log::info!("{message}"),
        LogLevel::Debug => log::debug!("{message}"),
    }
}
