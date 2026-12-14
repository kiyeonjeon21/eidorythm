//! Node properties by name, with typed access for setting values and
//! editing keyframes, and the matching read access for the catalogue.

use eidorythm_scene::{
    Animatable, Clip, Color, Easing, ErrorCode, FontWeight, Keyframe, Node, NodeContent,
    PathCommand, PropertyName, Size, Stroke, Vec2,
};
use eidorythm_time::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::apply::Failure;
use crate::batch::{path_segments, pointer, shape_mismatch};

/// A mutable reference to an animatable property.
pub(crate) enum Animated<'a> {
    Vec2(&'a mut Animatable<Vec2>),
    Number(&'a mut Animatable<f64>),
    Size(&'a mut Animatable<Size>),
    Color(&'a mut Animatable<Color>),
}

/// The kind of a node with its indefinite article, for messages: `"a rect"`,
/// `"an ellipse"`.
pub(crate) fn with_article(content: &NodeContent) -> String {
    let kind = content.kind();
    let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {kind}")
}

/// The property lookup, written once and expanded for `&mut Node`, which
/// the edit operations use, and for `&Node`, which the catalogue uses, so
/// the two cannot disagree about which node has which property.
///
/// One expansion defines the slot enum `$slot_type`, the helper `$paint`
/// that finds the fill and stroke of a shape, the lookup `$slot`, and
/// `$slot_type::animated`, which narrows a slot to its animatable value of
/// type `$animated`. `[$($mut)?]` is `[mut]` or `[]`, and `$option` is the
/// matching `Option` accessor, `as_mut` or `as_ref`.
macro_rules! property_lookup {
    (
        $(#[$slot_doc:meta])*
        slot_type: $slot_type:ident,
        paint: $paint:ident,
        slot: $slot:ident,
        animated: $animated:ident,
        reference: [$($mut:tt)?],
        option: $option:ident,
    ) => {
        $(#[$slot_doc])*
        pub(crate) enum $slot_type<'a> {
            Vec2(&'a $($mut)? Animatable<Vec2>),
            Number(&'a $($mut)? Animatable<f64>),
            Size(&'a $($mut)? Animatable<Size>),
            Color(&'a $($mut)? Animatable<Color>),
            Fill(&'a $($mut)? Option<Animatable<Color>>),
            Clip(&'a $($mut)? Option<Clip>),
            Stroke(&'a $($mut)? Option<Stroke>),
            Commands(&'a $($mut)? Vec<PathCommand>),
            Font(&'a $($mut)? Option<String>),
            FontWeight(&'a $($mut)? FontWeight),
            Id(&'a $($mut)? String),
        }

        /// The fill and stroke of a shape node, or `None` for other kinds.
        fn $paint(
            content: &$($mut)? NodeContent,
        ) -> Option<(&$($mut)? Option<Animatable<Color>>, &$($mut)? Option<Stroke>)> {
            match content {
                NodeContent::Rect(rect) => Some((&$($mut)? rect.fill, &$($mut)? rect.stroke)),
                NodeContent::RoundedRect(rect) => {
                    Some((&$($mut)? rect.fill, &$($mut)? rect.stroke))
                }
                NodeContent::Ellipse(ellipse) => {
                    Some((&$($mut)? ellipse.fill, &$($mut)? ellipse.stroke))
                }
                NodeContent::Path(path) => Some((&$($mut)? path.fill, &$($mut)? path.stroke)),
                NodeContent::Group(_)
                | NodeContent::Text(_)
                | NodeContent::Image(_)
                | NodeContent::Composition(_) => None,
            }
        }

        /// The property of the node, or why the node does not have it.
        pub(crate) fn $slot(
            node: &$($mut)? Node,
            property: PropertyName,
        ) -> Result<$slot_type<'_>, String> {
            let kind = with_article(&node.content);
            let missing = || format!("{kind} node has no property {}", property.as_str());
            let content = &$($mut)? node.content;
            match property {
                PropertyName::TransformAnchor => {
                    Ok($slot_type::Vec2(&$($mut)? node.transform.anchor))
                }
                PropertyName::TransformPosition => {
                    Ok($slot_type::Vec2(&$($mut)? node.transform.position))
                }
                PropertyName::TransformScale => {
                    Ok($slot_type::Vec2(&$($mut)? node.transform.scale))
                }
                PropertyName::TransformRotation => {
                    Ok($slot_type::Number(&$($mut)? node.transform.rotation))
                }
                PropertyName::Opacity => Ok($slot_type::Number(&$($mut)? node.opacity)),
                PropertyName::Clip => Ok($slot_type::Clip(&$($mut)? node.clip)),
                PropertyName::ContentSize => match content {
                    NodeContent::Rect(rect) => Ok($slot_type::Size(&$($mut)? rect.size)),
                    NodeContent::RoundedRect(rect) => Ok($slot_type::Size(&$($mut)? rect.size)),
                    NodeContent::Ellipse(ellipse) => {
                        Ok($slot_type::Size(&$($mut)? ellipse.size))
                    }
                    NodeContent::Image(image) => Ok($slot_type::Size(&$($mut)? image.size)),
                    NodeContent::Group(_)
                    | NodeContent::Path(_)
                    | NodeContent::Text(_)
                    | NodeContent::Composition(_) => Err(missing()),
                },
                PropertyName::ContentCornerRadius => match content {
                    NodeContent::RoundedRect(rect) => {
                        Ok($slot_type::Number(&$($mut)? rect.corner_radius))
                    }
                    _ => Err(missing()),
                },
                PropertyName::ContentFill => match $paint(content) {
                    Some((fill, _)) => Ok($slot_type::Fill(fill)),
                    None => Err(missing()),
                },
                PropertyName::ContentStroke => match $paint(content) {
                    Some((_, stroke)) => Ok($slot_type::Stroke(stroke)),
                    None => Err(missing()),
                },
                PropertyName::ContentStrokeColor | PropertyName::ContentStrokeWidth => {
                    let Some((_, stroke)) = $paint(content) else {
                        return Err(missing());
                    };
                    let Some(stroke) = stroke.$option() else {
                        return Err(format!(
                            "the node's stroke is null, so it has no property {}; set content.stroke first",
                            property.as_str()
                        ));
                    };
                    Ok(if property == PropertyName::ContentStrokeColor {
                        $slot_type::Color(&$($mut)? stroke.color)
                    } else {
                        $slot_type::Number(&$($mut)? stroke.width)
                    })
                }
                PropertyName::ContentCommands => match content {
                    NodeContent::Path(path) => Ok($slot_type::Commands(&$($mut)? path.commands)),
                    _ => Err(missing()),
                },
                PropertyName::ContentFont
                | PropertyName::ContentFontWeight
                | PropertyName::ContentFontSize
                | PropertyName::ContentLetterSpacing
                | PropertyName::ContentColor => {
                    let NodeContent::Text(text) = content else {
                        return Err(missing());
                    };
                    Ok(match property {
                        PropertyName::ContentFont => $slot_type::Font(&$($mut)? text.font),
                        PropertyName::ContentFontWeight => {
                            $slot_type::FontWeight(&$($mut)? text.font_weight)
                        }
                        PropertyName::ContentFontSize => {
                            $slot_type::Number(&$($mut)? text.font_size)
                        }
                        PropertyName::ContentLetterSpacing => {
                            $slot_type::Number(&$($mut)? text.letter_spacing)
                        }
                        _ => $slot_type::Color(&$($mut)? text.color),
                    })
                }
                PropertyName::ContentAsset => match content {
                    NodeContent::Image(image) => Ok($slot_type::Id(&$($mut)? image.asset)),
                    _ => Err(missing()),
                },
                PropertyName::ContentComposition => match content {
                    NodeContent::Composition(reference) => {
                        Ok($slot_type::Id(&$($mut)? reference.composition))
                    }
                    _ => Err(missing()),
                },
            }
        }

        impl<'a> $slot_type<'a> {
            /// The property as an animatable value, or why it is not one.
            pub(crate) fn animated(self) -> Result<$animated<'a>, String> {
                match self {
                    Self::Vec2(target) => Ok($animated::Vec2(target)),
                    Self::Number(target) => Ok($animated::Number(target)),
                    Self::Size(target) => Ok($animated::Size(target)),
                    Self::Color(target) => Ok($animated::Color(target)),
                    Self::Fill(Some(target)) => Ok($animated::Color(target)),
                    Self::Fill(None) => Err(
                        "the node's fill is null, so it has no keyframes; set content.fill first"
                            .to_owned(),
                    ),
                    Self::Clip(_)
                    | Self::Stroke(_)
                    | Self::Commands(_)
                    | Self::FontWeight(_)
                    | Self::Font(_)
                    | Self::Id(_) => Err("the property is not animatable".to_owned()),
                }
            }
        }
    };
}

property_lookup! {
    /// A mutable reference to one property of a node, typed by the
    /// property's value type.
    slot_type: Slot,
    paint: paint,
    slot: slot,
    animated: Animated,
    reference: [mut],
    option: as_mut,
}

property_lookup! {
    /// A shared reference to one property of a node, typed by the property's
    /// value type: the read twin of [`Slot`].
    ///
    /// Its `animated` narrows it to the slot of the animatable value itself,
    /// one of the `Vec2`, `Number`, `Size` and `Color` variants, exactly when
    /// [`Slot::animated`] succeeds for the same property of the same node.
    slot_type: SlotRef,
    paint: paint_ref,
    slot: slot_ref,
    animated: SlotRef,
    reference: [],
    option: as_ref,
}

impl Slot<'_> {
    /// Replaces the property's whole value with `value` read as the
    /// property's type.
    pub(crate) fn set(self, value: &Value) -> Result<(), String> {
        match self {
            Self::Vec2(target) => *target = typed(value)?,
            Self::Number(target) => *target = typed(value)?,
            Self::Size(target) => *target = typed(value)?,
            Self::Color(target) => *target = typed(value)?,
            Self::Fill(target) => *target = typed(value)?,
            Self::Clip(target) => *target = typed(value)?,
            Self::Stroke(target) => *target = typed(value)?,
            Self::Commands(target) => *target = typed(value)?,
            Self::Font(target) => *target = typed(value)?,
            Self::FontWeight(target) => *target = typed(value)?,
            Self::Id(target) => *target = typed(value)?,
        }
        Ok(())
    }
}

impl Animated<'_> {
    /// Changes the value, the easing or both of the keyframe at `time`.
    pub(crate) fn set_keyframe(
        self,
        time: Timestamp,
        value: Option<&Value>,
        easing: Option<Easing>,
    ) -> Result<(), Failure> {
        match self {
            Self::Vec2(target) => set_keyframe(target, time, value, easing),
            Self::Number(target) => set_keyframe(target, time, value, easing),
            Self::Size(target) => set_keyframe(target, time, value, easing),
            Self::Color(target) => set_keyframe(target, time, value, easing),
        }
    }

    /// Adds a keyframe at `time`, converting a static value to a keyframe
    /// list.
    pub(crate) fn insert_keyframe(
        self,
        time: Timestamp,
        value: &Value,
        easing: Easing,
    ) -> Result<(), Failure> {
        match self {
            Self::Vec2(target) => insert_keyframe(target, time, value, easing),
            Self::Number(target) => insert_keyframe(target, time, value, easing),
            Self::Size(target) => insert_keyframe(target, time, value, easing),
            Self::Color(target) => insert_keyframe(target, time, value, easing),
        }
    }

    /// Removes the keyframe at `time`.
    pub(crate) fn remove_keyframe(self, time: Timestamp) -> Result<(), Failure> {
        match self {
            Self::Vec2(target) => remove_keyframe(target, time),
            Self::Number(target) => remove_keyframe(target, time),
            Self::Size(target) => remove_keyframe(target, time),
            Self::Color(target) => remove_keyframe(target, time),
        }
    }
}

/// The keyframes of a keyframed property, or the failure for a static one.
fn keyframes<T>(target: &mut Animatable<T>) -> Result<&mut Vec<Keyframe<T>>, Failure> {
    match target {
        Animatable::Keyframes(keyframes) => Ok(keyframes),
        Animatable::Static(_) => Err(Failure::new(
            ErrorCode::UnknownKeyframe,
            "the property is static, so it has no keyframes",
        )),
    }
}

/// The index of the keyframe at exactly `time`.
fn keyframe_at<T>(keyframes: &[Keyframe<T>], time: Timestamp) -> Result<usize, Failure> {
    keyframes
        .iter()
        .position(|keyframe| keyframe.time == time)
        .ok_or_else(|| {
            Failure::new(
                ErrorCode::UnknownKeyframe,
                format!("the property has no keyframe at time {time}"),
            )
        })
}

fn set_keyframe<T: Serialize + DeserializeOwned>(
    target: &mut Animatable<T>,
    time: Timestamp,
    value: Option<&Value>,
    easing: Option<Easing>,
) -> Result<(), Failure> {
    let keyframes = keyframes(target)?;
    let index = keyframe_at(keyframes, time)?;
    let value = value
        .map(|value| typed(value).map_err(|message| Failure::new(ErrorCode::InvalidValue, message)))
        .transpose()?;
    if let Some(keyframe) = keyframes.get_mut(index) {
        if let Some(value) = value {
            keyframe.value = value;
        }
        if let Some(easing) = easing {
            keyframe.easing = easing;
        }
    }
    Ok(())
}

fn insert_keyframe<T: Serialize + DeserializeOwned>(
    target: &mut Animatable<T>,
    time: Timestamp,
    value: &Value,
    easing: Easing,
) -> Result<(), Failure> {
    let value = typed(value).map_err(|message| Failure::new(ErrorCode::InvalidValue, message))?;
    let keyframe = Keyframe {
        time,
        value,
        easing,
    };
    match target {
        Animatable::Static(_) => *target = Animatable::Keyframes(vec![keyframe]),
        Animatable::Keyframes(keyframes) => {
            let index = keyframes.partition_point(|existing| existing.time < time);
            if keyframes
                .get(index)
                .is_some_and(|existing| existing.time == time)
            {
                return Err(Failure::new(
                    ErrorCode::KeyframesDuplicateTime,
                    format!("the property already has a keyframe at time {time}"),
                ));
            }
            keyframes.insert(index, keyframe);
        }
    }
    Ok(())
}

fn remove_keyframe<T>(target: &mut Animatable<T>, time: Timestamp) -> Result<(), Failure> {
    let keyframes = keyframes(target)?;
    let index = keyframe_at(keyframes, time)?;
    keyframes.remove(index);
    Ok(())
}

/// Reads `value` as exactly the type `T`, in its documented JSON form.
///
/// Derived deserialize impls also accept forms the format does not define,
/// such as an object written as a positional array, so the value must also
/// have the JSON shape `T` is written in.
pub(crate) fn typed<T: Serialize + DeserializeOwned>(value: &Value) -> Result<T, String> {
    let typed: T = serde_path_to_error::deserialize(value).map_err(|err| {
        let segments = path_segments(err.path());
        if segments.is_empty() {
            err.inner().to_string()
        } else {
            format!("{}: {}", pointer(&segments), err.inner())
        }
    })?;
    let written = serde_json::to_value(&typed).map_err(|err| err.to_string())?;
    let mut segments = Vec::new();
    match shape_mismatch(&written, Some(value), &mut segments) {
        None => Ok(typed),
        Some(message) if segments.is_empty() => Err(message),
        Some(message) => Err(format!("{}: {message}", pointer(&segments))),
    }
}
