use crate::codec::{TreeCodec, TreeKey};
use crate::error::TreeError;
use crate::reader::{LoadMode, TreeReader};
use crate::writer::{TreeWriter, null};
use acacia_binary::{Table, Value};
use acacia_core::{AssetRef, Entity, Resource};
use alloc::string::{String, ToString};
use uuid::Uuid;

pub(crate) fn written<T: TreeCodec>(mut value: T) -> Result<Value, TreeError> {
    value.write(&mut TreeWriter::new())
}

pub(crate) fn read<T: TreeCodec>(tree: &Value) -> Result<T, TreeError> {
    let root = Table::new();
    T::read_new(&mut TreeReader::new(LoadMode::Strict, &root, false), tree)
}

fn text(value: &str) -> Value {
    Value::String(String::from(value))
}

struct Texture;
impl Resource for Texture {}

#[test]
fn integers_keep_their_managed_range_and_bits() {
    assert_eq!(written(u64::MAX - 1), Ok(Value::Integer(-2)));
    assert_eq!(read::<u64>(&Value::Integer(-2)), Ok(u64::MAX - 1));
    assert_eq!(read::<u8>(&Value::Integer(255)), Ok(255));
    assert_eq!(
        read::<u32>(&Value::Integer(-1))
            .expect_err("negative")
            .to_string(),
        "Expected an integer in UInt32 range (0 to 4294967295), found the integer -1."
    );
    assert_eq!(
        read::<i16>(&Value::Float(1.0))
            .expect_err("float")
            .to_string(),
        "Expected an integer, found the number 1."
    );
}

#[test]
fn floats_are_finite_doubles() {
    assert_eq!(written(-0.25f32), Ok(Value::Float(-0.25)));
    assert_eq!(
        written(f32::NAN).expect_err("nan").to_string(),
        "NaN is not a finite number."
    );
    assert_eq!(
        written(f64::NEG_INFINITY).expect_err("inf").to_string(),
        "-Infinity is not a finite number."
    );
    assert_eq!(read::<f32>(&Value::Integer(3)), Ok(3.0));
}

#[test]
fn chars_fit_one_utf16_unit() {
    assert_eq!(written('é'), Ok(text("é")));
    assert_eq!(
        written('\u{1F600}').expect_err("pair").to_string(),
        "U+1F600 needs two UTF-16 units, but a char holds one."
    );
}

#[test]
fn strings_are_never_null() {
    assert_eq!(
        read::<String>(&null()).expect_err("null").to_string(),
        "Expected a string, found a table."
    );
    assert_eq!(read::<Option<String>>(&null()), Ok(None));
    assert_eq!(written(Option::<String>::None), Ok(null()));
}

#[test]
fn engine_ids_write_their_managed_forms() {
    let id = "00112233-4455-6677-8899-aabbccddeeff";
    assert_eq!(written(Uuid::try_parse(id).expect("id")), Ok(text(id)));
    let entity = read::<Entity>(&Value::Integer(-5)).expect("entity");
    assert_eq!(
        (entity.index(), entity.generation()),
        (0xFFFF_FFFB, u32::MAX)
    );
    assert_eq!(written(entity), Ok(Value::Integer(-5)));
    assert_eq!(written(AssetRef::<Texture>::nil()), Ok(text("")));
    let asset = read::<AssetRef<Texture>>(&text(id)).expect("asset");
    assert_eq!(written(asset), Ok(text(id)));
    assert!(
        read::<AssetRef<Texture>>(&text(""))
            .expect("empty")
            .is_nil()
    );
}

#[test]
fn a_present_option_reads_into_its_value() {
    let root = Table::new();
    let mut reader = TreeReader::new(LoadMode::Strict, &root, false);
    let mut present = Some(4i32);
    present
        .read_into(&mut reader, &Value::Integer(12))
        .expect("reads");
    assert_eq!(present, Some(12));
    present.read_into(&mut reader, &null()).expect("null");
    assert_eq!(present, None);
}

#[test]
fn keys_spell_integers_in_decimal_and_escape_text() {
    assert_eq!(u64::MAX.encode_key().as_deref(), Ok("18446744073709551615"));
    assert_eq!(i8::decode_key("-128"), Ok(-128));
    assert_eq!(
        u8::decode_key("256").expect_err("wide").detail(),
        "Arithmetic operation resulted in an overflow."
    );
    assert_eq!(String::from("$gold").encode_key().as_deref(), Ok("$$gold"));
    assert_eq!(String::decode_key("$$gold").as_deref(), Ok("$gold"));
}
