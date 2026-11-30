//! The 004 live-tracking integration tests, in one test binary. Cargo builds each file in
//! `tests/` as its own linked binary, and twelve of them for 004 filled the CI runner's disk
//! ("No space left on device" on #66). Each module is one former `tests/live_*.rs` file,
//! unchanged apart from its `common` import.

#[path = "../common/mod.rs"]
mod common;

mod delay;
mod delay_log;
mod hub;
mod inbox;
mod lifecycle;
mod matching;
mod positions;
mod replacement;
mod sse_http;
mod status;
mod trips_http;
mod vehicles_http;
