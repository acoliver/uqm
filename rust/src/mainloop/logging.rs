//! One stderr sink for tracing, log records and captured process diagnostics.
use std::io::Write;

pub fn init(log_file: Option<&str>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if let Some(path) = log_file {
        uqm_platform::os::stderr::redirect_stderr(path.as_ref())?;
    }
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_ansi(false)
        .try_init()?;
    Ok(())
}

/// Called after service workers and the durable observer have finished.
pub fn finish() -> std::io::Result<()> {
    std::io::stderr().flush()
}
