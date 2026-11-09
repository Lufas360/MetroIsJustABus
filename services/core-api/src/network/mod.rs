//! Network and schedules (feature 001): a validated snapshot of the real network, loaded after
//! migrations and served read-only. See `specs/001-network-and-schedules/`.

pub mod answers;
pub mod snapshot;

use std::sync::Mutex;

use contracts::network::TimetableKind;

/// The one timetable an environment serves (NET-013).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActiveTimetable {
    #[default]
    Official,
    Derived,
}

impl ActiveTimetable {
    /// Reads `ACTIVE_TIMETABLE`: `official` (the default) or `derived` (R13).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        match get("ACTIVE_TIMETABLE").as_deref() {
            None | Some("official") => Ok(Self::Official),
            Some("derived") => Ok(Self::Derived),
            Some(other) => Err(format!(
                "ACTIVE_TIMETABLE must be official or derived, not {other:?}"
            )),
        }
    }

    pub fn kind(self) -> TimetableKind {
        match self {
            Self::Official => TimetableKind::Official,
            Self::Derived => TimetableKind::Derived,
        }
    }

    /// The value stored in `timetables.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::Derived => "derived",
        }
    }
}

/// What the readiness check reports about the snapshot. `None` until the first result.
#[derive(Default)]
pub struct NetworkStatus {
    outcome: Mutex<Option<Result<(), String>>>,
}

impl NetworkStatus {
    pub fn set(&self, outcome: Result<(), String>) {
        *self.outcome.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
    }

    /// `Err(reason)` until a load has succeeded, and after a refused snapshot.
    pub fn check(&self) -> Result<(), String> {
        self.outcome
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| Err("the network snapshot has not been loaded".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active(value: Option<&str>) -> Result<ActiveTimetable, String> {
        ActiveTimetable::from_lookup(|_| value.map(str::to_owned))
    }

    #[test]
    fn the_active_timetable_defaults_to_official_and_refuses_other_values() {
        assert_eq!(active(None), Ok(ActiveTimetable::Official));
        assert_eq!(active(Some("official")), Ok(ActiveTimetable::Official));
        assert_eq!(active(Some("derived")), Ok(ActiveTimetable::Derived));
        assert!(active(Some("weekly")).is_err());
    }

    #[test]
    fn the_status_is_not_ready_until_a_result_is_set() {
        let status = NetworkStatus::default();
        assert!(status.check().is_err());
        status.set(Ok(()));
        assert!(status.check().is_ok());
    }
}
