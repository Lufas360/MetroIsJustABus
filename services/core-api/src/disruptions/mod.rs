//! Disruptions (feature 005; FR-02, FR-14, FR-37): automatic disruptions from 004's delay feed,
//! the passenger and staff views, and operator precedence. Specified in `specs/005-disruptions/`.
//!
//! - [`rules`]: the pure state machine (crossings, hold, blocking), no I/O.
//! - [`store`]: rows, locks, history, net publishing and the per-trip transaction.
//! - [`worker`]: the background pass over the feed and the timers.
//! - [`staff`]: staff changes, operator precedence and the period timers.
//! - [`handlers`]: the HTTP routes.

pub mod handlers;
pub mod rules;
pub mod staff;
pub mod store;
pub mod worker;

use std::time::Duration;

/// D-07: an automatic disruption opens when a trip's delay exceeds this many seconds. A constant,
/// not configuration (spec ASM-03).
pub const THRESHOLD_SECONDS: i32 = 300;

/// Settings of this feature (research R16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    /// DIS-004: how long a close waits for the delay to stay at 5 minutes or less.
    pub close_hold: Duration,
    /// DIS-027: processing counts as behind past this lag.
    pub lag_threshold: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            close_hold: Duration::from_secs(300),
            lag_threshold: Duration::from_secs(60),
        }
    }
}

impl Config {
    /// Reads `DISRUPTIONS_CLOSE_HOLD_SECONDS` and `DISRUPTIONS_LAG_THRESHOLD_SECONDS`; a value that
    /// is not a positive whole number of seconds is refused with a message naming the variable.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let defaults = Self::default();
        let seconds = |name: &str, default: Duration| -> Result<Duration, String> {
            match get(name) {
                None => Ok(default),
                Some(text) => match text.trim().parse::<u64>() {
                    Ok(value) if value > 0 => Ok(Duration::from_secs(value)),
                    _ => Err(format!(
                        "{name} must be a positive whole number of seconds, not {text:?}"
                    )),
                },
            }
        };
        Ok(Self {
            close_hold: seconds("DISRUPTIONS_CLOSE_HOLD_SECONDS", defaults.close_hold)?,
            lag_threshold: seconds("DISRUPTIONS_LAG_THRESHOLD_SECONDS", defaults.lag_threshold)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_owner_hold_and_the_planned_lag_threshold() {
        let config = Config::from_lookup(|_| None).unwrap();
        assert_eq!(config.close_hold, Duration::from_secs(300));
        assert_eq!(config.lag_threshold, Duration::from_secs(60));
    }

    #[test]
    fn values_are_read_and_invalid_ones_name_the_variable() {
        let config = Config::from_lookup(|name| match name {
            "DISRUPTIONS_CLOSE_HOLD_SECONDS" => Some("120".into()),
            "DISRUPTIONS_LAG_THRESHOLD_SECONDS" => Some(" 30 ".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(config.close_hold, Duration::from_secs(120));
        assert_eq!(config.lag_threshold, Duration::from_secs(30));
        for bad in ["0", "-5", "five", "1.5", ""] {
            let error = Config::from_lookup(|name| {
                (name == "DISRUPTIONS_CLOSE_HOLD_SECONDS").then(|| bad.to_owned())
            })
            .unwrap_err();
            assert!(error.contains("DISRUPTIONS_CLOSE_HOLD_SECONDS"), "{error}");
        }
    }
}
