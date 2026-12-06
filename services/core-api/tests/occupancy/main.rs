//! The 012 occupancy integration tests, in one test binary (research R15), as 004's
//! `tests/live/`. Every module is declared here from the start (T013), so each task fills only its
//! own file.

#[path = "../common/mod.rs"]
mod common;

mod capacity;
mod counts;
mod durability;
mod hub;
mod independence;
mod matching;
mod ordering;
mod passenger_http;
mod report;
mod staff_http;
