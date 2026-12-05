//! Passes and renewal (feature 011): the 3-day pass and the auto-renewing monthly pass.
//! Pure rules live in [`period`] and [`step`]; every function that depends on time takes
//! `now` as an argument (research R12).

pub mod period;
pub mod step;
