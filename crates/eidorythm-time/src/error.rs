//! Error types shared by every fallible operation in the crate.

use core::fmt;

use crate::{Rational, Timestamp};

/// An error produced by a time computation or by parsing a time literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TimeError {
    /// A rational was constructed with a denominator of zero.
    ZeroDenominator,
    /// A value was divided by zero.
    DivisionByZero,
    /// The exact result does not fit in an `i64` numerator and denominator.
    Overflow,
    /// A frame rate was zero or negative.
    NonPositiveFrameRate {
        /// The rejected rate in frames per second.
        rate: Rational,
    },
    /// A time range was given an end before its start.
    InvalidRange {
        /// The requested start.
        start: Timestamp,
        /// The requested end, which is before `start`.
        end: Timestamp,
    },
    /// A time remap with a scale of zero has no inverse.
    ZeroScale,
    /// A string is not a valid time literal.
    Parse {
        /// What is wrong with the literal.
        kind: ParseErrorKind,
    },
}

/// The reason a time literal failed to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParseErrorKind {
    /// The input is empty.
    Empty,
    /// No digit precedes the decimal point, the slash, or the end of input
    /// (for example `"."`, `".5"` or `"-"`).
    MissingIntegerDigits,
    /// A decimal point is not followed by a digit (for example `"1."`).
    MissingFractionDigits,
    /// A denominator after `/` has no digits (for example `"1/"`).
    MissingDenominatorDigits,
    /// A character that is not allowed at this position.
    InvalidCharacter {
        /// Byte offset of the character in the input.
        index: usize,
        /// The offending character.
        character: char,
    },
    /// The literal is well formed but its exact value does not fit in an
    /// `i64` numerator and denominator.
    Overflow,
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroDenominator => f.write_str("denominator is zero"),
            Self::DivisionByZero => f.write_str("division by zero"),
            Self::Overflow => f.write_str("exact result does not fit in 64-bit integers"),
            Self::NonPositiveFrameRate { rate } => {
                write!(f, "frame rate must be positive, got {rate}")
            }
            Self::InvalidRange { start, end } => {
                write!(f, "time range end {end} is before its start {start}")
            }
            Self::ZeroScale => f.write_str("time remap with zero scale has no inverse"),
            Self::Parse { kind } => write!(f, "invalid time literal: {kind}"),
        }
    }
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("input is empty"),
            Self::MissingIntegerDigits => f.write_str("expected at least one integer digit"),
            Self::MissingFractionDigits => {
                f.write_str("expected at least one digit after the decimal point")
            }
            Self::MissingDenominatorDigits => {
                f.write_str("expected at least one digit after the slash")
            }
            Self::InvalidCharacter { index, character } => {
                write!(f, "unexpected character {character:?} at byte {index}")
            }
            Self::Overflow => f.write_str("value does not fit in 64-bit integers"),
        }
    }
}

impl std::error::Error for TimeError {}

impl From<ParseErrorKind> for TimeError {
    fn from(kind: ParseErrorKind) -> Self {
        Self::Parse { kind }
    }
}
