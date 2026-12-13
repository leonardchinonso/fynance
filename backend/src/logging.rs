//! Tracing subscriber setup for the `fynance` binary.
//!
//! `FYNANCE_LOG_FORMAT=json` switches to one JSON object per line (spans
//! included) for log shippers; anything else keeps the plain text format.
//! ANSI colours are only emitted when the log stream is a terminal, so
//! `docker logs` and redirected files stay free of escape codes.

use std::io::IsTerminal;

use tracing_subscriber::EnvFilter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Plain,
    Json,
}

impl LogFormat {
    /// Parse `FYNANCE_LOG_FORMAT`; unset or unrecognised values mean plain.
    pub fn from_env_value(raw: Option<&str>) -> Self {
        match raw.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("json") => Self::Json,
            _ => Self::Plain,
        }
    }
}

fn use_ansi(format: LogFormat, is_terminal: bool) -> bool {
    format == LogFormat::Plain && is_terminal
}

pub fn init(filter: EnvFilter) {
    let format = LogFormat::from_env_value(std::env::var("FYNANCE_LOG_FORMAT").ok().as_deref());
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(use_ansi(format, std::io::stdout().is_terminal()));
    match format {
        LogFormat::Json => builder.json().init(),
        LogFormat::Plain => builder.init(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_defaults_to_plain() {
        assert_eq!(LogFormat::from_env_value(None), LogFormat::Plain);
        assert_eq!(LogFormat::from_env_value(Some("")), LogFormat::Plain);
        assert_eq!(LogFormat::from_env_value(Some("pretty")), LogFormat::Plain);
    }

    #[test]
    fn json_is_case_and_space_insensitive() {
        assert_eq!(LogFormat::from_env_value(Some("json")), LogFormat::Json);
        assert_eq!(LogFormat::from_env_value(Some(" JSON ")), LogFormat::Json);
        assert_eq!(LogFormat::from_env_value(Some("plain")), LogFormat::Plain);
    }

    #[test]
    fn ansi_only_for_plain_output_on_a_terminal() {
        assert!(use_ansi(LogFormat::Plain, true));
        assert!(!use_ansi(LogFormat::Plain, false));
        assert!(!use_ansi(LogFormat::Json, true));
    }
}
