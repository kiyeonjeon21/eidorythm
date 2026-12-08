//! Structured evaluation errors.

use core::fmt;

use eidorythm_scene::{ErrorCode, MAX_TOTAL_NESTING_DEPTH};
use eidorythm_time::{Duration, Timestamp};

/// Why a composition could not be evaluated.
///
/// The first four variants can happen for any project; the last four only
/// for a project that [`eidorythm_scene::validate`] would reject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// No composition has the requested id.
    UnknownComposition {
        /// The requested id.
        composition: String,
    },
    /// The requested time is below 0 or at or after the composition's
    /// duration.
    TimeOutOfRange {
        /// The id of the composition.
        composition: String,
        /// The requested time.
        time: Timestamp,
        /// The composition's duration, the first time outside its range.
        duration: Duration,
    },
    /// An exact time computed for a node does not fit in 64-bit integers.
    TimeOverflow {
        /// The id of the node.
        node_id: String,
    },
    /// A value of a node is NaN or infinite after evaluation.
    NonFiniteResult {
        /// The id of the node.
        node_id: String,
        /// The property, such as `"opacity"` or `"transform"`.
        property: &'static str,
    },
    /// A `composition` node refers to a composition id that does not exist.
    DanglingCompositionReference {
        /// The id of the node.
        node_id: String,
        /// The missing composition id.
        composition: String,
    },
    /// A `composition` node places a composition that is already being
    /// evaluated, so the compositions contain each other.
    CompositionCycle {
        /// The id of the node.
        node_id: String,
        /// The composition that would contain itself.
        composition: String,
    },
    /// A keyframed property of a node has no keyframes.
    EmptyKeyframes {
        /// The id of the node.
        node_id: String,
        /// The property, such as `"opacity"` or `"transform/position"`.
        property: &'static str,
    },
    /// A node is nested deeper than
    /// [`eidorythm_scene::MAX_TOTAL_NESTING_DEPTH`], counting through the
    /// compositions it is placed in.
    NestingTooDeep {
        /// The id of the first node past the limit.
        node_id: String,
    },
}

impl EvalError {
    /// The stable error code of this error, as reported in diagnostics.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::UnknownComposition { .. } => ErrorCode::UnknownComposition,
            Self::TimeOutOfRange { .. } => ErrorCode::TimeOutOfRange,
            Self::TimeOverflow { .. } => ErrorCode::TimeOverflow,
            Self::NonFiniteResult { .. } => ErrorCode::NonFiniteResult,
            Self::DanglingCompositionReference { .. } => ErrorCode::DanglingCompositionReference,
            Self::CompositionCycle { .. } => ErrorCode::CompositionCycle,
            Self::EmptyKeyframes { .. } => ErrorCode::EmptyKeyframes,
            Self::NestingTooDeep { .. } => ErrorCode::LimitNestingDepth,
        }
    }

    /// The id of the node the error is about, if it is about one.
    pub fn node_id(&self) -> Option<&str> {
        match self {
            Self::UnknownComposition { .. } | Self::TimeOutOfRange { .. } => None,
            Self::TimeOverflow { node_id }
            | Self::NonFiniteResult { node_id, .. }
            | Self::DanglingCompositionReference { node_id, .. }
            | Self::CompositionCycle { node_id, .. }
            | Self::EmptyKeyframes { node_id, .. }
            | Self::NestingTooDeep { node_id } => Some(node_id),
        }
    }
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownComposition { composition } => {
                write!(f, "there is no composition with id {composition:?}")
            }
            Self::TimeOutOfRange {
                composition,
                time,
                duration,
            } => write!(
                f,
                "time {time} is outside the composition {composition:?}, which runs from 0 up to but not including {duration}"
            ),
            Self::TimeOverflow { node_id } => write!(
                f,
                "a time of node {node_id:?} does not fit in 64-bit integers"
            ),
            Self::NonFiniteResult { node_id, property } => write!(
                f,
                "the {property} of node {node_id:?} evaluates to a number that is NaN or infinite"
            ),
            Self::DanglingCompositionReference {
                node_id,
                composition,
            } => write!(
                f,
                "node {node_id:?} places the composition {composition:?}, which does not exist"
            ),
            Self::CompositionCycle {
                node_id,
                composition,
            } => write!(
                f,
                "node {node_id:?} places the composition {composition:?} inside itself"
            ),
            Self::EmptyKeyframes { node_id, property } => {
                write!(f, "the {property} of node {node_id:?} has no keyframes")
            }
            Self::NestingTooDeep { node_id } => write!(
                f,
                "node {node_id:?} is nested more than {MAX_TOTAL_NESTING_DEPTH} levels deep, counting through placed compositions"
            ),
        }
    }
}

impl std::error::Error for EvalError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_variants() {
        let node_id = || "n".to_owned();
        let cases = [
            (
                EvalError::UnknownComposition {
                    composition: "c".to_owned(),
                },
                "unknown_composition",
                None,
            ),
            (
                EvalError::TimeOutOfRange {
                    composition: "c".to_owned(),
                    time: Timestamp::from_secs(3),
                    duration: Duration::from_secs(3),
                },
                "time_out_of_range",
                None,
            ),
            (
                EvalError::TimeOverflow { node_id: node_id() },
                "time_overflow",
                Some("n"),
            ),
            (
                EvalError::NonFiniteResult {
                    node_id: node_id(),
                    property: "opacity",
                },
                "non_finite_result",
                Some("n"),
            ),
            (
                EvalError::DanglingCompositionReference {
                    node_id: node_id(),
                    composition: "c".to_owned(),
                },
                "dangling_composition_reference",
                Some("n"),
            ),
            (
                EvalError::CompositionCycle {
                    node_id: node_id(),
                    composition: "c".to_owned(),
                },
                "composition_cycle",
                Some("n"),
            ),
            (
                EvalError::EmptyKeyframes {
                    node_id: node_id(),
                    property: "opacity",
                },
                "empty_keyframes",
                Some("n"),
            ),
            (
                EvalError::NestingTooDeep { node_id: node_id() },
                "limit_nesting_depth",
                Some("n"),
            ),
        ];
        for (error, code, node) in cases {
            assert_eq!(error.code().as_str(), code);
            assert_eq!(error.node_id(), node);
            assert!(!error.to_string().is_empty());
        }
    }

    #[test]
    fn out_of_range_message_names_the_range() {
        let error = EvalError::TimeOutOfRange {
            composition: "main".to_owned(),
            time: Timestamp::from_secs(10),
            duration: Duration::from_secs(10),
        };
        assert_eq!(
            error.to_string(),
            "time 10 is outside the composition \"main\", which runs from 0 up to but not including 10"
        );
    }
}
