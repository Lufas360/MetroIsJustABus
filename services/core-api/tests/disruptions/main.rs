//! The 005 disruption integration tests, in one test binary, as 004 did: each file in `tests/`
//! is its own linked binary, and too many of them filled the CI runner's disk on #66. The
//! modules replace the `tests/disruptions_*.rs` files named in `specs/005-disruptions/tasks.md`:
//! `feed` (T013), `auto` (T014), `events` (T008, T015), `read` (T020) and `operator` (T024).

#[path = "../common/mod.rs"]
mod common;

mod auto;
mod events;
mod feed;
mod operator;
mod read;
mod support;
