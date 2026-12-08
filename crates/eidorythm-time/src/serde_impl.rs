//! String encoding of the time types for serde and JSON Schema.
//!
//! [`Rational`], [`Timestamp`], [`Duration`] and [`FrameRate`] are written as
//! their `Display` string (`"30"`, `"5/2"`, `"30000/1001"`) and read back
//! through [`Rational`]'s `FromStr`, which also accepts exact decimals such as
//! `"2.5"`.
//! A string keeps every value exact: a JSON number would invite readers to
//! treat time as a float.
//! Values are normalized on load, so `"2/4"` reads as 1/2 and writes as
//! `"1/2"`.

#[cfg(feature = "serde")]
mod serde_support {
    use core::fmt;
    use core::marker::PhantomData;

    use serde::de::{self, Deserializer, Visitor};
    use serde::ser::Serializer;
    use serde::{Deserialize, Serialize};

    use crate::{Duration, FrameRate, Rational, TimeError, Timestamp};

    /// Reads one time string and converts it with `convert`.
    struct TimeVisitor<T> {
        expecting: &'static str,
        convert: fn(Rational) -> Result<T, TimeError>,
        marker: PhantomData<T>,
    }

    impl<T> Visitor<'_> for TimeVisitor<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.expecting)
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<T, E> {
            value
                .parse::<Rational>()
                .and_then(self.convert)
                .map_err(|err| E::custom(format_args!("invalid {}: {err}", self.expecting)))
        }
    }

    fn deserialize_time<'de, D: Deserializer<'de>, T>(
        deserializer: D,
        expecting: &'static str,
        convert: fn(Rational) -> Result<T, TimeError>,
    ) -> Result<T, D::Error> {
        deserializer.deserialize_str(TimeVisitor {
            expecting,
            convert,
            marker: PhantomData,
        })
    }

    /// Writes the `Display` string, for example `"5/2"`.
    impl Serialize for Rational {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_str(self)
        }
    }

    /// Reads `n`, `n/d` or an exact decimal such as `"2.5"`; a zero
    /// denominator or an out-of-range value is an error.
    impl<'de> Deserialize<'de> for Rational {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserialize_time(deserializer, "rational number string", Ok)
        }
    }

    /// Writes the seconds as a `Display` string, for example `"5/2"`.
    impl Serialize for Timestamp {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_str(self)
        }
    }

    /// Reads seconds in any form [`Rational`] accepts.
    impl<'de> Deserialize<'de> for Timestamp {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserialize_time(deserializer, "timestamp string in seconds", |seconds| {
                Ok(Self::new(seconds))
            })
        }
    }

    /// Writes the seconds as a `Display` string, for example `"5/2"`.
    impl Serialize for Duration {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_str(self)
        }
    }

    /// Reads seconds in any form [`Rational`] accepts.
    impl<'de> Deserialize<'de> for Duration {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserialize_time(deserializer, "duration string in seconds", |seconds| {
                Ok(Self::new(seconds))
            })
        }
    }

    /// Writes frames per second as a `Display` string, for example
    /// `"30000/1001"`.
    impl Serialize for FrameRate {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_str(self)
        }
    }

    /// Reads frames per second in any form [`Rational`] accepts, through
    /// [`FrameRate::from_rational`], so zero and negative rates are errors.
    impl<'de> Deserialize<'de> for FrameRate {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserialize_time(
                deserializer,
                "frame rate string in frames per second",
                Self::from_rational,
            )
        }
    }
}

#[cfg(feature = "schemars")]
mod schemars_support {
    use std::borrow::Cow;

    use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

    use crate::{Duration, FrameRate, Rational, Timestamp};

    /// A signed integer, fraction or decimal literal, as `FromStr` accepts it.
    const RATIONAL_PATTERN: &str = r"^[+-]?[0-9]+(\.[0-9]+|/[0-9]+)?$";

    /// Like [`RATIONAL_PATTERN`] without a minus sign; zero is still matched
    /// by the pattern and rejected on load.
    const POSITIVE_PATTERN: &str = r"^\+?[0-9]+(\.[0-9]+|/[0-9]+)?$";

    fn string_schema(pattern: &str, description: &str) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": pattern,
            "description": description,
        })
    }

    impl JsonSchema for Rational {
        fn schema_name() -> Cow<'static, str> {
            "Rational".into()
        }

        fn schema_id() -> Cow<'static, str> {
            concat!(module_path!(), "::Rational").into()
        }

        fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
            string_schema(
                RATIONAL_PATTERN,
                "An exact rational number written as an integer (\"30\"), a fraction \
                 (\"30000/1001\") or a decimal (\"2.5\"). The denominator must not be zero. \
                 Values are normalized, so \"2/4\" is saved as \"1/2\".",
            )
        }
    }

    impl JsonSchema for Timestamp {
        fn schema_name() -> Cow<'static, str> {
            "Timestamp".into()
        }

        fn schema_id() -> Cow<'static, str> {
            concat!(module_path!(), "::Timestamp").into()
        }

        fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
            string_schema(
                RATIONAL_PATTERN,
                "A point in time in seconds, as an exact rational string such as \"0\", \
                 \"5/2\" or \"2.5\".",
            )
        }
    }

    impl JsonSchema for Duration {
        fn schema_name() -> Cow<'static, str> {
            "Duration".into()
        }

        fn schema_id() -> Cow<'static, str> {
            concat!(module_path!(), "::Duration").into()
        }

        fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
            string_schema(
                RATIONAL_PATTERN,
                "A signed length of time in seconds, as an exact rational string such as \
                 \"10\", \"5/2\" or \"2.5\".",
            )
        }
    }

    impl JsonSchema for FrameRate {
        fn schema_name() -> Cow<'static, str> {
            "FrameRate".into()
        }

        fn schema_id() -> Cow<'static, str> {
            concat!(module_path!(), "::FrameRate").into()
        }

        fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
            string_schema(
                POSITIVE_PATTERN,
                "Frames per second as an exact positive rational string such as \"30\" or \
                 \"30000/1001\". Zero and negative rates are rejected.",
            )
        }
    }
}
