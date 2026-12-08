//! Tests for the optional `serde` and `schemars` support.
//!
//! Run with `cargo test -p eidorythm-time --features serde,schemars`; without
//! the features this target compiles to no tests.

#[cfg(feature = "serde")]
mod serde_strings {
    use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};
    use proptest::prelude::*;
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use serde_json::{Value, json};

    fn r(num: i64, den: i64) -> Rational {
        Rational::new(num, den).unwrap()
    }

    fn save<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap()
    }

    fn load<T: DeserializeOwned>(json: Value) -> Result<T, serde_json::Error> {
        serde_json::from_value(json)
    }

    fn load_str<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
        serde_json::from_str(text)
    }

    #[test]
    fn rational_round_trips_as_display_string() {
        for (value, text) in [
            (r(30, 1), "\"30\""),
            (r(5, 2), "\"5/2\""),
            (r(-5, 2), "\"-5/2\""),
            (r(30000, 1001), "\"30000/1001\""),
            (Rational::ZERO, "\"0\""),
            (r(i64::MAX, 1), "\"9223372036854775807\""),
        ] {
            assert_eq!(save(&value), text);
            assert_eq!(load_str::<Rational>(text).unwrap(), value);
        }
    }

    #[test]
    fn timestamp_duration_and_frame_rate_round_trip() {
        let t = Timestamp::new(r(5, 2));
        assert_eq!(save(&t), "\"5/2\"");
        assert_eq!(load_str::<Timestamp>("\"5/2\"").unwrap(), t);

        let d = Duration::new(r(-7, 3));
        assert_eq!(save(&d), "\"-7/3\"");
        assert_eq!(load_str::<Duration>("\"-7/3\"").unwrap(), d);

        for (rate, text) in [
            (FrameRate::FPS_30, "\"30\""),
            (FrameRate::NTSC_30, "\"30000/1001\""),
            (FrameRate::new(25, 2).unwrap(), "\"25/2\""),
        ] {
            assert_eq!(save(&rate), text);
            assert_eq!(load_str::<FrameRate>(text).unwrap(), rate);
        }
    }

    #[test]
    fn values_are_normalized_on_load() {
        let half: Rational = load(json!("2/4")).unwrap();
        assert_eq!(half, r(1, 2));
        assert_eq!(save(&half), "\"1/2\"");

        let t: Timestamp = load(json!("2.5")).unwrap();
        assert_eq!(t.as_rational(), r(5, 2));
        assert_eq!(save(&t), "\"5/2\"");

        let d: Duration = load(json!("+10/5")).unwrap();
        assert_eq!(d.as_rational(), r(2, 1));
        assert_eq!(save(&d), "\"2\"");

        let rate: FrameRate = load(json!("60/2")).unwrap();
        assert_eq!(rate, FrameRate::FPS_30);
        assert_eq!(save(&rate), "\"30\"");
    }

    #[test]
    fn zero_denominator_is_rejected() {
        let input = json!("1/0");
        let err = load::<Rational>(input.clone()).unwrap_err();
        assert!(err.to_string().contains("denominator is zero"), "{err}");
        assert!(load::<Timestamp>(input.clone()).is_err());
        assert!(load::<Duration>(input.clone()).is_err());
        assert!(load::<FrameRate>(input).is_err());
    }

    #[test]
    fn malformed_strings_are_rejected() {
        for text in ["", "1.", ".5", "1e3", " 1", "1/-2", "1/2/3", "abc"] {
            assert!(load::<Rational>(json!(text)).is_err(), "{text:?}");
        }
        // Out of range for i64 parts.
        assert!(load::<Rational>(json!("9223372036854775808")).is_err());
    }

    #[test]
    fn non_string_input_is_rejected() {
        for input in [
            json!(30),
            json!(2.5),
            json!(null),
            json!(true),
            json!([1, 2]),
            json!({"num": 1, "den": 2}),
        ] {
            let err = load::<Rational>(input.clone()).unwrap_err();
            assert!(err.to_string().contains("rational number string"), "{err}");
            assert!(load::<Timestamp>(input.clone()).is_err(), "{input}");
            assert!(load::<Duration>(input.clone()).is_err(), "{input}");
            assert!(load::<FrameRate>(input.clone()).is_err(), "{input}");
        }
    }

    #[test]
    fn non_positive_frame_rate_is_rejected() {
        for text in ["0", "-0", "0/5", "-30", "-1/2", "-2.5"] {
            let err = load::<FrameRate>(json!(text)).unwrap_err();
            assert!(
                err.to_string().contains("must be positive"),
                "{text}: {err}"
            );
        }
        // The same strings are fine for the signed types.
        assert_eq!(load::<Rational>(json!("0")).unwrap(), Rational::ZERO);
        assert_eq!(
            load::<Duration>(json!("-30")).unwrap(),
            Duration::from_secs(-30)
        );
    }

    proptest! {
        #[test]
        fn every_rational_round_trips(
            value in (any::<i64>(), any::<i64>())
                .prop_filter_map("valid rational", |(num, den)| Rational::new(num, den).ok())
        ) {
            let text = save(&value);
            prop_assert_eq!(&text, &format!("\"{value}\""));
            prop_assert_eq!(load_str::<Rational>(&text).unwrap(), value);
            prop_assert_eq!(load_str::<Timestamp>(&text).unwrap(), Timestamp::new(value));
            prop_assert_eq!(load_str::<Duration>(&text).unwrap(), Duration::new(value));
            match FrameRate::from_rational(value) {
                Ok(rate) => prop_assert_eq!(load_str::<FrameRate>(&text).unwrap(), rate),
                Err(_) => prop_assert!(load_str::<FrameRate>(&text).is_err()),
            }
        }
    }
}

#[cfg(feature = "schemars")]
mod json_schema {
    use eidorythm_time::{Duration, FrameRate, Rational, Timestamp};
    use schemars::{JsonSchema, SchemaGenerator, schema_for};
    use serde_json::{Value, json};

    fn assert_string_schema<T: JsonSchema>(name: &str, pattern: &str) {
        let schema = schema_for!(T).to_value();
        assert_eq!(schema["title"], json!(name), "{schema}");
        assert_eq!(schema["type"], json!("string"), "{schema}");
        assert_eq!(schema["pattern"], json!(pattern), "{schema}");
        assert!(
            schema["description"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "{schema}"
        );
    }

    #[test]
    fn types_describe_patterned_strings() {
        let signed = r"^[+-]?[0-9]+(\.[0-9]+|/[0-9]+)?$";
        assert_string_schema::<Rational>("Rational", signed);
        assert_string_schema::<Timestamp>("Timestamp", signed);
        assert_string_schema::<Duration>("Duration", signed);
        assert_string_schema::<FrameRate>("FrameRate", r"^\+?[0-9]+(\.[0-9]+|/[0-9]+)?$");
    }

    #[test]
    fn types_are_referenced_as_named_definitions() {
        let mut generator = SchemaGenerator::default();
        for (schema, name) in [
            (generator.subschema_for::<Rational>(), "Rational"),
            (generator.subschema_for::<Timestamp>(), "Timestamp"),
            (generator.subschema_for::<Duration>(), "Duration"),
            (generator.subschema_for::<FrameRate>(), "FrameRate"),
        ] {
            assert_eq!(
                schema.to_value(),
                json!({ "$ref": format!("#/$defs/{name}") })
            );
        }
        let definitions = generator.take_definitions(false);
        let mut names: Vec<&str> = definitions.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["Duration", "FrameRate", "Rational", "Timestamp"]);
        for definition in definitions.values() {
            assert_eq!(definition["type"], Value::from("string"), "{definition}");
        }
    }
}
