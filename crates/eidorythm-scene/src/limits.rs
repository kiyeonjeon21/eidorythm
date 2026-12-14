//! Resource limits a valid project stays within.
//!
//! [`crate::validate`] reports a project that exceeds any of these with one of
//! the `limit_*` error codes. The limits keep every valid project small enough
//! to load, walk and later render without exhausting memory or time.

/// The most nodes a project may contain, counted over all compositions and
/// all nesting levels.
///
/// Exceeding it is reported as [`crate::ErrorCode::LimitNodeCount`] at the
/// first node past the limit, in document order.
pub const MAX_NODES: usize = 10_000;

/// The deepest a node may be nested: a composition's top-level nodes are at
/// depth 1, their children at depth 2, and so on.
///
/// Exceeding it is reported as [`crate::ErrorCode::LimitNestingDepth`] at the
/// first node of each branch that is deeper than the limit.
///
/// A document whose nodes nest exactly this deep stays well inside
/// [`crate::MAX_JSON_DEPTH`]: a node at depth `k` is a JSON value at depth
/// `3k + 2`, and the deepest value inside a node is 7 levels further down, so
/// depth 32 needs 105 of the 120 JSON levels.
pub const MAX_NESTING_DEPTH: usize = 32;

/// The deepest a node may end up once every `composition` node is replaced
/// by the nodes of the composition it places: the node's depth in its own
/// composition plus the depth of each `composition` node it is reached
/// through.
///
/// A composition's top-level nodes placed by a `composition` node at depth
/// `d` are at depth `d + 1`. The limit bounds how deeply evaluation recurses
/// through nested compositions, so evaluating any valid project fits the
/// stack of any thread.
///
/// Exceeding it is reported as [`crate::ErrorCode::LimitNestingDepth`] at
/// each `composition` node that places a composition within the limit but
/// takes its nodes past the limit.
pub const MAX_TOTAL_NESTING_DEPTH: usize = 128;

/// The largest canvas width or height of a composition, in pixels.
///
/// Exceeding it is reported as [`crate::ErrorCode::LimitCanvasSize`].
pub const MAX_CANVAS_DIMENSION: u32 = 8192;

/// The largest canvas area of a composition, in pixels (4096 x 4096).
///
/// This equals the largest canvas the renderer in `eidorythm-render` accepts
/// (its `MAX_PIXELS`), so every valid composition fits a render target.
/// Exceeding it is reported as [`crate::ErrorCode::LimitCanvasSize`].
pub const MAX_CANVAS_PIXELS: u64 = 16_777_216;

/// The most frames a composition may have: two hours at 30 frames per second.
///
/// A composition's frame count is `ceil(duration * frame_rate)`, computed with
/// exact rational arithmetic; a product too large to represent counts as over
/// the limit. Exceeding it is reported as
/// [`crate::ErrorCode::LimitFrameCount`].
pub const MAX_FRAMES: u64 = 216_000;

/// The longest a node's optional name may be, in Unicode scalar values
/// (Rust `char`s).
///
/// A longer name is reported as [`crate::ErrorCode::InvalidName`] at the
/// node's `name` member.
pub const MAX_NAME_LENGTH: usize = 256;
