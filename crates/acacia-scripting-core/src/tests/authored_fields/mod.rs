//! Strict-reading tests for [`AuthoredScriptFields`].
//!
//! Field values are authored as TOML for readability, then encoded to the AVAL
//! table payload the runtime actually stages - so these tests exercise the exact
//! `authoring TOML -> binary -> strict read` path the pipeline runs.

use super::*;
use acacia_binary::binary_value::encode_table;
use alloc::borrow::ToOwned;
use alloc::vec;

fn fields(toml_text: &str) -> AuthoredScriptFields {
    let table: acacia_binary::Table = toml::from_str(toml_text).expect("valid TOML");
    AuthoredScriptFields::parse(&encode_table(&table).unwrap()).expect("valid payload")
}

#[test]
fn v1_empty_table_has_no_authored_fields() {
    let f = fields("");
    assert!(f.is_empty());
    assert_eq!(f.len(), 0);
    // Every reader returns None (keep-default) on an empty table.
    assert_eq!(f.read_i32("anything").unwrap(), None);
    assert_eq!(f.read_string("anything").unwrap(), None);
}

#[test]
fn zero_byte_blob_is_invalid_payload() {
    let err = AuthoredScriptFields::parse(&[]).unwrap_err();
    assert!(matches!(err, AuthoredFieldError::InvalidPayload(_)));
}

#[test]
fn absent_field_is_none_not_error() {
    let f = fields("present = 1\n");
    assert_eq!(f.read_i32("missing").unwrap(), None);
    assert_eq!(f.read_i32("present").unwrap(), Some(1));
}

#[test]
fn corrupt_blob_is_invalid_payload() {
    // A non-empty blob that does not start with the AVAL magic is undecodable.
    let err = AuthoredScriptFields::parse(&[0xff, 0xfe]).unwrap_err();
    assert!(matches!(err, AuthoredFieldError::InvalidPayload(_)));
}

#[test]
fn truncated_blob_is_invalid_payload() {
    // A well-formed payload with its tail lopped off must be rejected, never
    // read partially.
    let mut good =
        encode_table(&toml::from_str::<acacia_binary::Table>("a = 1\nb = \"hi\"\n").unwrap())
            .unwrap();
    good.pop();
    let err = AuthoredScriptFields::parse(&good).unwrap_err();
    assert!(matches!(err, AuthoredFieldError::InvalidPayload(_)));
}

#[test]
fn signed_integers_round_trip_within_range() {
    let f = fields("a = -128\nb = 32767\nc = 2147483647\nd = 9223372036854775807\n");
    assert_eq!(f.read_i8("a").unwrap(), Some(-128));
    assert_eq!(f.read_i16("b").unwrap(), Some(32767));
    assert_eq!(f.read_i32("c").unwrap(), Some(2147483647));
    assert_eq!(f.read_i64("d").unwrap(), Some(9223372036854775807));
}

#[test]
fn unsigned_integers_round_trip_within_range() {
    let f = fields("a = 255\nb = 65535\nc = 4294967295\n");
    assert_eq!(f.read_u8("a").unwrap(), Some(255));
    assert_eq!(f.read_u16("b").unwrap(), Some(65535));
    assert_eq!(f.read_u32("c").unwrap(), Some(4294967295));
}

#[test]
fn u64_accepts_integer_and_large_decimal_string() {
    let f = fields("small = 42\nbig = \"18446744073709551615\"\n");
    assert_eq!(f.read_u64("small").unwrap(), Some(42));
    assert_eq!(f.read_u64("big").unwrap(), Some(u64::MAX));
}

#[test]
fn u64_decimal_string_padding_is_ascii_whitespace_only() {
    let f = fields("spaced = \" 42 \"\nnbsp = \"\u{a0}42\"\n");
    assert_eq!(f.read_u64("spaced").unwrap(), Some(42));
    // A no-break space stays in the string, so it is not a decimal u64.
    let err = f.read_u64("nbsp").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch {
            expected: "u64",
            ..
        }
    ));
}

#[test]
fn integer_out_of_range_is_a_hard_error() {
    let f = fields("a = 200\n");
    let err = f.read_i8("a").unwrap_err();
    assert!(matches!(
        err,
        AuthoredFieldError::TypeMismatch { expected: "i8", .. }
    ));

    let negative = fields("a = -1\n");
    assert!(negative.read_u8("a").is_err(), "negative into unsigned");
}

#[test]
fn wrong_kind_is_a_hard_error() {
    let f = fields("a = \"not an int\"\n");
    let err = f.read_i32("a").unwrap_err();
    match err {
        AuthoredFieldError::TypeMismatch {
            field, expected, ..
        } => {
            assert_eq!(field, "a");
            assert_eq!(expected, "i32");
        }
        other => panic!("expected TypeMismatch, got {other:?}"),
    }
}

#[test]
fn floats_accept_int_or_float_and_reject_non_finite() {
    let f = fields("a = 1.5\nb = 3\nc = nan\nd = inf\n");
    assert_eq!(f.read_f32("a").unwrap(), Some(1.5));
    assert_eq!(f.read_f64("b").unwrap(), Some(3.0));
    assert!(f.read_f32("c").is_err(), "NaN rejected");
    assert!(f.read_f64("d").is_err(), "Inf rejected");
}

#[test]
fn f32_rejects_values_that_overflow_to_infinity() {
    // A value that fits f64 but overflows f32 narrows to inf and is rejected,
    // while the same value reads fine as an f64.
    let g = fields("a = 1e308\n");
    assert!(g.read_f32("a").is_err());
    assert_eq!(g.read_f64("a").unwrap(), Some(1e308));
}

#[test]
fn bools_and_strings() {
    let f = fields("flag = true\ntext = \"hello\"\n");
    assert_eq!(f.read_bool("flag").unwrap(), Some(true));
    assert_eq!(f.read_string("text").unwrap(), Some("hello".to_owned()));
    assert!(f.read_bool("text").is_err());
    assert!(f.read_string("flag").is_err());
}

#[test]
fn chars_from_single_char_string_or_code_point() {
    let f = fields("a = \"x\"\nb = 97\nmulti = \"xy\"\n");
    assert_eq!(f.read_char("a").unwrap(), Some('x'));
    assert_eq!(f.read_char("b").unwrap(), Some('a'));
    assert!(f.read_char("multi").is_err(), "multi-char string rejected");
}

#[test]
fn vectors_require_exact_arity_of_finite_numbers() {
    let f = fields(
        "v2 = [1.0, 2.0]\nv3 = [1, 2, 3]\nv4 = [0.5, 1.5, 2.5, 3.5]\nq = [0.0, 0.0, 0.0, 1.0]\n",
    );
    assert_eq!(f.read_vec2("v2").unwrap(), Some(Vec2::new(1.0, 2.0)));
    assert_eq!(f.read_vec3("v3").unwrap(), Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(
        f.read_vec4("v4").unwrap(),
        Some(Vec4::new(0.5, 1.5, 2.5, 3.5))
    );
    assert_eq!(
        f.read_quat("q").unwrap(),
        Some(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0))
    );
}

#[test]
fn vector_wrong_arity_or_non_number_is_an_error() {
    let short = fields("v = [1.0, 2.0]\n");
    assert!(short.read_vec3("v").is_err(), "2 components for a Vec3");

    let non_numeric = fields("v = [1.0, \"nope\", 3.0]\n");
    assert!(non_numeric.read_vec3("v").is_err());

    let not_array = fields("v = 3.0\n");
    assert!(not_array.read_vec3("v").is_err());

    let non_finite = fields("v = [1.0, inf, 3.0]\n");
    assert!(non_finite.read_vec3("v").is_err());
}

#[test]
fn quoted_dotted_keys_resolve() {
    // Node files may author keys like `"Old.Speed" = 2.5`.
    let f = fields("\"Old.Speed\" = 2.5\n");
    assert_eq!(f.read_f32("Old.Speed").unwrap(), Some(2.5));
}

#[test]
fn unknown_keys_are_ignored() {
    let f = fields("known = 1\nunknown = 2\n");
    assert_eq!(f.read_i32("known").unwrap(), Some(1));
    // Never reading `unknown` is exactly how it is ignored; it stays in the table.
    assert!(f.contains("unknown"));
}

#[test]
fn display_names_the_field_and_type() {
    let f = fields("hp = \"lots\"\n");
    let err = f.read_i32("hp").unwrap_err();
    let text = err.to_string();
    assert!(text.contains("hp"), "{text}");
    assert!(text.contains("i32"), "{text}");
}

// ---- Lists -----------------------------------------------------------------

#[test]
fn lists_read_every_supported_element_kind() {
    let f = fields(concat!(
        "flags = [true, false]\n",
        "counts = [1, 2, 3]\n",
        "speeds = [1.5, 2, -0.25]\n",
        "names = [\"alpha\", \"beta\"]\n",
        "initials = [\"a\", \"b\"]\n",
        "big = [\"18446744073709551615\", 7]\n",
        "waypoints = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\n",
        "spins = [[0.0, 0.0, 0.0, 1.0]]\n",
    ));
    assert_eq!(
        f.read_list::<bool>("flags").unwrap(),
        Some(vec![true, false])
    );
    assert_eq!(f.read_list::<i32>("counts").unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(f.read_list::<u8>("counts").unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(
        f.read_list::<f32>("speeds").unwrap(),
        Some(vec![1.5, 2.0, -0.25])
    );
    assert_eq!(
        f.read_list::<f64>("speeds").unwrap(),
        Some(vec![1.5, 2.0, -0.25])
    );
    assert_eq!(
        f.read_list::<String>("names").unwrap(),
        Some(vec!["alpha".to_owned(), "beta".to_owned()])
    );
    assert_eq!(
        f.read_list::<char>("initials").unwrap(),
        Some(vec!['a', 'b'])
    );
    // The large-`u64` decimal-string escape hatch works per element too.
    assert_eq!(f.read_list::<u64>("big").unwrap(), Some(vec![u64::MAX, 7]));
    assert_eq!(
        f.read_list::<Vec3>("waypoints").unwrap(),
        Some(vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)])
    );
    assert_eq!(
        f.read_list::<Quat>("spins").unwrap(),
        Some(vec![Quat::from_xyzw(0.0, 0.0, 0.0, 1.0)])
    );
}

#[test]
fn an_empty_list_is_a_value_and_an_absent_list_is_not() {
    // TOML's `[]` carries no element type, and it does not need to: the reader
    // knows what it is filling. Empty reads as an empty Vec; absent stays None
    // so the member keeps its `Default`.
    let f = fields("empty = []\n");
    assert_eq!(f.read_list::<f32>("empty").unwrap(), Some(Vec::new()));
    assert_eq!(f.read_list::<String>("empty").unwrap(), Some(Vec::new()));
    assert_eq!(f.read_list::<Vec3>("empty").unwrap(), Some(Vec::new()));
    assert_eq!(f.read_list::<f32>("absent").unwrap(), None);
}

#[test]
fn a_non_array_list_field_names_the_list_type() {
    let f = fields("speeds = 2.5\n");
    let err = f.read_list::<f32>("speeds").unwrap_err();
    assert!(
        matches!(&err, AuthoredFieldError::TypeMismatch { field, expected, .. }
            if field == "speeds" && *expected == "Vec<f32>"),
        "{err:?}"
    );
    assert!(err.to_string().contains("found a float"), "{err}");
}

#[test]
fn a_bad_element_is_reported_against_its_index() {
    let f = fields("speeds = [1.0, \"nope\", 3.0]\n");
    let err = f.read_list::<f32>("speeds").unwrap_err();
    assert!(
        matches!(&err, AuthoredFieldError::TypeMismatch { field, expected, .. }
            if field == "speeds[1]" && *expected == "f32"),
        "{err:?}"
    );
}

#[test]
fn element_rules_are_the_scalar_rules() {
    // Out of range, non-finite, and wrong arity all fail as elements exactly as
    // they fail as whole fields.
    let out_of_range = fields("counts = [1, 999]\n");
    assert!(out_of_range.read_list::<u8>("counts").is_err());
    assert!(out_of_range.read_list::<i32>("counts").is_ok());

    let non_finite = fields("speeds = [1.0, nan]\n");
    assert!(non_finite.read_list::<f32>("speeds").is_err());

    let short_vector = fields("waypoints = [[1.0, 2.0]]\n");
    assert!(short_vector.read_list::<Vec3>("waypoints").is_err());
    assert!(short_vector.read_list::<Vec2>("waypoints").is_ok());
}

#[test]
fn a_list_of_arrays_is_never_a_nested_list() {
    // `[[1.0, 2.0, 3.0]]` is a one-element `Vec<Vec3>`, and there is no reading
    // of it as a list of lists: no `Vec<T>` implements `AuthoredElement`, so
    // `read_list::<Vec<f32>>` does not compile. Reading the inner array as a
    // scalar element of a flat list is the mismatch that proves the same thing
    // at run time.
    let f = fields("waypoints = [[1.0, 2.0, 3.0]]\n");
    let err = f.read_list::<f32>("waypoints").unwrap_err();
    assert!(
        matches!(&err, AuthoredFieldError::TypeMismatch { field, .. } if field == "waypoints[0]"),
        "{err:?}"
    );
}

mod nested;
