//! Canonical saving of projects.

use core::fmt;

use serde::Serialize;
use serde::ser;

use crate::model::Project;

/// Why a project could not be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// A number is NaN or infinite, which JSON cannot represent.
    NonFiniteNumber {
        /// The JSON Pointer of the number.
        path: String,
    },
    /// The serializer failed for another reason.
    Serialize(String),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteNumber { path } => {
                write!(f, "the number at {path:?} is not finite")
            }
            Self::Serialize(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SaveError {}

/// Writes a project in canonical form.
///
/// The canonical form is `serde_json`'s pretty printing (two-space indent)
/// of the data model, members in declaration order, every member present
/// except a node's `name`, which is left out when the node has none,
/// followed by one newline. Floats are written in their shortest form that
/// reads back to the same value, so saving a loaded canonical document
/// reproduces it byte for byte.
///
/// # Errors
///
/// Returns [`SaveError::NonFiniteNumber`] if any number is NaN or infinite,
/// instead of writing it as `null`.
pub fn to_canonical_string(project: &Project) -> Result<String, SaveError> {
    project.serialize(&mut FiniteCheck::default())?;
    let mut out = serde_json::to_string_pretty(project)
        .map_err(|err| SaveError::Serialize(err.to_string()))?;
    out.push('\n');
    Ok(out)
}

impl ser::Error for SaveError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::Serialize(msg.to_string())
    }
}

/// A serializer that writes nothing and fails on the first non-finite float,
/// tracking the JSON Pointer to it.
#[derive(Default)]
struct FiniteCheck {
    path: Vec<String>,
}

impl FiniteCheck {
    fn check(&self, value: f64) -> Result<(), SaveError> {
        if value.is_finite() {
            return Ok(());
        }
        let mut path = String::new();
        for segment in &self.path {
            path.push('/');
            path.push_str(&segment.replace('~', "~0").replace('/', "~1"));
        }
        Err(SaveError::NonFiniteNumber { path })
    }

    fn nested<T: ?Sized + Serialize>(
        &mut self,
        segment: impl Into<String>,
        value: &T,
    ) -> Result<(), SaveError> {
        self.path.push(segment.into());
        value.serialize(&mut *self)?;
        self.path.pop();
        Ok(())
    }
}

/// The state of a sequence, map or struct being checked.
struct Compound<'a> {
    check: &'a mut FiniteCheck,
    index: usize,
    key: String,
    /// Whether this compound pushed a variant segment that `end` must pop.
    variant: bool,
}

impl<'a> Compound<'a> {
    fn new(check: &'a mut FiniteCheck, variant: Option<&'static str>) -> Self {
        if let Some(variant) = variant {
            check.path.push(variant.to_owned());
        }
        Self {
            check,
            index: 0,
            key: String::new(),
            variant: variant.is_some(),
        }
    }

    fn element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SaveError> {
        self.check.nested(self.index.to_string(), value)?;
        self.index += 1;
        Ok(())
    }

    fn finish(self) -> Result<(), SaveError> {
        if self.variant {
            self.check.path.pop();
        }
        Ok(())
    }
}

impl<'a> ser::Serializer for &'a mut FiniteCheck {
    type Ok = ();
    type Error = SaveError;
    type SerializeSeq = Compound<'a>;
    type SerializeTuple = Compound<'a>;
    type SerializeTupleStruct = Compound<'a>;
    type SerializeTupleVariant = Compound<'a>;
    type SerializeMap = Compound<'a>;
    type SerializeStruct = Compound<'a>;
    type SerializeStructVariant = Compound<'a>;

    fn serialize_bool(self, _: bool) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_f32(self, value: f32) -> Result<(), SaveError> {
        self.check(f64::from(value))
    }
    fn serialize_f64(self, value: f64) -> Result<(), SaveError> {
        self.check(value)
    }
    fn serialize_char(self, _: char) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), SaveError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), SaveError> {
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), SaveError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), SaveError> {
        self.nested(variant, value)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, None))
    }
    fn serialize_tuple(self, _: usize) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, None))
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, None))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, Some(variant)))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, None))
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, None))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Compound<'a>, SaveError> {
        Ok(Compound::new(self, Some(variant)))
    }
}

impl ser::SerializeSeq for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SaveError> {
        self.element(value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

impl ser::SerializeTuple for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SaveError> {
        self.element(value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

impl ser::SerializeTupleStruct for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SaveError> {
        self.element(value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

impl ser::SerializeTupleVariant for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SaveError> {
        self.element(value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

impl ser::SerializeMap for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), SaveError> {
        // The model has no maps; this only keeps the checker complete.
        self.key = match serde_json::to_value(key) {
            Ok(serde_json::Value::String(text)) => text,
            Ok(other) => other.to_string(),
            Err(err) => return Err(SaveError::Serialize(err.to_string())),
        };
        Ok(())
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SaveError> {
        let key = core::mem::take(&mut self.key);
        self.check.nested(key, value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

impl ser::SerializeStruct for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SaveError> {
        self.check.nested(key, value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

impl ser::SerializeStructVariant for Compound<'_> {
    type Ok = ();
    type Error = SaveError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SaveError> {
        self.check.nested(key, value)
    }
    fn end(self) -> Result<(), SaveError> {
        self.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Animatable, Easing, Keyframe};

    #[test]
    fn non_finite_numbers_are_errors_with_a_path() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut project = Project::starter();
            project.compositions[0].nodes[0].opacity = Animatable::Keyframes(vec![Keyframe {
                time: eidorythm_time::Timestamp::ZERO,
                value: 1.0,
                easing: Easing::CubicBezier {
                    x1: 0.0,
                    y1: bad,
                    x2: 1.0,
                    y2: 1.0,
                },
            }]);
            assert_eq!(
                to_canonical_string(&project),
                Err(SaveError::NonFiniteNumber {
                    path: "/compositions/0/nodes/0/opacity/keyframes/0/easing/cubic_bezier/y1"
                        .to_owned()
                })
            );
        }
    }

    #[test]
    fn canonical_output_ends_with_one_newline() {
        let text = to_canonical_string(&Project::starter()).unwrap();
        assert!(text.ends_with("}\n"));
        assert!(!text.ends_with("\n\n"));
    }
}
