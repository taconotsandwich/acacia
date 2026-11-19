use super::{
    byte_item, int32_item, integer_in_range, require_array_between, singles, to_asset_id, to_char,
    to_double, to_finite_single, to_single, to_uuid,
};
use acacia_binary::Value;
use alloc::string::{String, ToString};
use alloc::vec;

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

#[test]
fn integers_must_fit_the_managed_range() {
    assert_eq!(
        integer_in_range(&Value::Integer(300), -128, 127, "SByte")
            .expect_err("range")
            .to_string(),
        "Expected an integer in SByte range (-128 to 127), found the integer 300."
    );
    assert_eq!(
        integer_in_range(&text("1"), 0, 255, "Byte")
            .expect_err("text")
            .to_string(),
        "Expected an integer, found the string '1'."
    );
}

#[test]
fn floats_take_integers_and_stay_finite() {
    assert_eq!(to_double(&Value::Integer(3)), Ok(3.0));
    assert_eq!(
        to_double(&Value::Boolean(true))
            .expect_err("bool")
            .to_string(),
        "Expected a number, found true."
    );
    assert_eq!(
        to_single(&Value::Float(1e300))
            .expect_err("wide")
            .to_string(),
        "Expected a number in Single range, found the number 1E+300."
    );
    assert_eq!(
        to_finite_single(&Value::Float(1e300), "x")
            .expect_err("wide")
            .to_string(),
        "Array item x must be a finite number in Single range."
    );
    assert_eq!(
        to_finite_single(&text("1"), "y")
            .expect_err("text")
            .to_string(),
        "Array item y must be numeric."
    );
}

#[test]
fn a_char_is_one_utf16_unit() {
    assert_eq!(to_char(&text("é")), Ok('é'));
    assert_eq!(
        to_char(&text("\u{1F600}")).expect_err("pair").to_string(),
        "Expected a single character, found the string '\u{1F600}'."
    );
    assert!(to_char(&text("ab")).is_err());
    assert!(to_char(&text("")).is_err());
}

#[test]
fn guids_read_only_the_hyphenated_form() {
    let id = "00112233-4455-6677-8899-AABBCCDDEEFF";
    assert_eq!(
        to_uuid(&text(&alloc::format!(" {id} ")))
            .expect("trimmed")
            .to_string(),
        id.to_lowercase()
    );
    assert_eq!(
        to_uuid(&text("00112233445566778899aabbccddeeff"))
            .expect_err("plain")
            .to_string(),
        "Expected a GUID in xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx form, found the string '00112233445566778899aabbccddeeff'."
    );
}

#[test]
fn asset_ids_take_every_guid_form_but_nil() {
    let id = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";
    let expected = Some(uuid::Uuid::try_parse(id).expect("id"));
    assert_eq!(to_asset_id(&text("")), Ok(None));
    assert_eq!(to_asset_id(&text(id)), Ok(expected));
    assert_eq!(to_asset_id(&text(&id.replace('-', ""))), Ok(expected));
    assert_eq!(
        to_asset_id(&text(&alloc::format!("{{{id}}}"))),
        Ok(expected)
    );
    assert_eq!(to_asset_id(&text(&alloc::format!("({id})"))), Ok(expected));
    for bad in [
        " ",
        "00000000-0000-0000-0000-000000000000",
        "urn:uuid:6f9619ff-8b86-d011-b42d-00cf4fc964ff",
        "nope",
    ] {
        assert_eq!(
            to_asset_id(&text(bad)).expect_err(bad).to_string(),
            alloc::format!("Expected an asset id, found the string '{bad}'.")
        );
    }
}

#[test]
fn arrays_need_their_length_and_items_their_range() {
    assert_eq!(
        singles(
            &Value::Array(vec![Value::Integer(1)]),
            "ToVector2",
            ["x", "y"]
        )
        .expect_err("short")
        .to_string(),
        "ToVector2 expected 2 elements, got 1."
    );
    assert_eq!(
        singles(&Value::Integer(1), "ToVector2", ["x", "y"])
            .expect_err("scalar")
            .to_string(),
        "ToVector2 expected an array."
    );
    assert_eq!(
        require_array_between(&Value::Array(vec![]), 3, 4, "ToColor")
            .expect_err("empty")
            .to_string(),
        "ToColor expected 3 or 4 elements, got 0."
    );
    assert_eq!(
        int32_item(&Value::Integer(i64::from(i32::MAX) + 1), "x")
            .expect_err("wide")
            .to_string(),
        "Array item x must be an integer in Int32 range."
    );
    assert_eq!(
        byte_item(&Value::Integer(256), "r")
            .expect_err("wide")
            .to_string(),
        "Array item r must be an integer from 0 to 255."
    );
}
