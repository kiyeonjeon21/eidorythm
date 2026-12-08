//! Exact time for Eidorythm.
//!
//! Every quantity in this crate is an integer rational number of seconds, so
//! frame boundaries at rates such as 30000/1001 never drift, however far into a
//! timeline they are.
//!
//! - [`Rational`] is a normalized `i64 / i64` fraction with checked arithmetic.
//! - [`Timestamp`] is a point in time and [`Duration`] a signed length of time,
//!   both measured in seconds.
//! - [`FrameRate`] converts between frame indices and timestamps exactly.
//! - [`TimeRange`] is a half-open interval `[start, end)`.
//! - [`TimeRemap`] maps a parent timeline onto a local one with an offset and a
//!   scale, and composes and inverts exactly.
//!
//! Decimal strings such as `"2.5"` parse straight into rationals with integer
//! arithmetic only (see [`Rational::parse_decimal`]); no floating point value is
//! involved at any step.
//!
//! Operations that can leave the `i64` range return [`TimeError`] instead of
//! panicking or wrapping.
//!
//! # Features
//!
//! Both features are off by default, and without them the crate has no
//! dependencies.
//!
//! - `serde`: [`Rational`], [`Timestamp`], [`Duration`] and [`FrameRate`]
//!   serialize as their `Display` string (`"30"`, `"5/2"`) and deserialize from
//!   any string their `FromStr` accepts, normalizing the value; a frame rate
//!   that is not positive is a deserialize error.
//! - `schemars`: the same four types implement `schemars::JsonSchema` as a
//!   string with a pattern and a description.
//!
//! ```
//! use eidorythm_time::{FrameRate, Rational, Timestamp};
//!
//! let rate = FrameRate::NTSC_30;
//! let t = rate.time_of_frame(1_000_000_000)?;
//! assert_eq!(t.as_rational(), Rational::new(1_000_000_000 * 1001, 30000)?);
//! assert_eq!(rate.frame_index(t)?, 1_000_000_000);
//!
//! let half: Timestamp = "2.5".parse()?;
//! assert_eq!(half.as_rational(), Rational::new(5, 2)?);
//! # Ok::<(), eidorythm_time::TimeError>(())
//! ```

#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod error;
mod frame_rate;
mod parse;
mod range;
mod rational;
mod remap;
#[cfg(any(feature = "serde", feature = "schemars"))]
mod serde_impl;
mod time;

pub use error::{ParseErrorKind, TimeError};
pub use frame_rate::FrameRate;
pub use range::TimeRange;
pub use rational::Rational;
pub use remap::TimeRemap;
pub use time::{Duration, Timestamp};
