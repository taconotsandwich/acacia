use acacia_core::engine::EntityBits;
use std::cell::Cell;

use acacia_core::Entity;

use super::*;
use crate::core::wire::{NetWire, decode, encode_into};

const ICON: Uuid = Uuid::from_u128(0x5f0c_1e2d_3b4a_4c5d_8e6f_7081_92a3_b4c5);

fn written(write: impl FnOnce(&mut NetWriter<'_>)) -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut NetWriter::new(&mut out));
    out
}

fn read<T>(bytes: &[u8], read: impl FnOnce(&mut NetReader<'_>) -> Result<T, NetError>) -> Result<T, NetError> {
    read(&mut NetReader::new(bytes))
}

fn error<T: fmt::Debug>(result: Result<T, NetError>) -> String {
    match result.unwrap_err() {
        NetError::Codec(message) | NetError::Transport(message) => message,
        other => other.to_string(),
    }
}

#[test]
fn primitives_write_the_postcard_encoding() {
    let bytes = written(|w| {
        w.write_bool(true);
        w.write_u8(200);
        w.write_i8(-5);
        w.write_u16(60_000);
        w.write_i16(-300);
        w.write_u32(70_000);
        w.write_i32(-123_456);
        w.write_u64(u64::MAX);
        w.write_i64(i64::MIN);
        w.write_f32(1.5);
        w.write_f64(-0.25);
        w.write_string("héllo");
        w.write_bytes(&[1, 2, 3]);
        w.write_seq_len(2);
        w.write_i32(-1);
        w.write_i32(300);
        w.write_option_tag(true);
        w.write_u16(9);
        w.write_option_tag(false);
        w.write_entity(Entity::PLACEHOLDER).unwrap();
        w.write_asset_id(AssetId::from_uuid(ICON));
        w.write_color(Color::new(1.0, 0.5, 0.25, 1.0));
    });
    let expected = postcard::to_stdvec(&(
        (true, 200u8, -5i8, 60_000u16, -300i16, 70_000u32, -123_456i32),
        (u64::MAX, i64::MIN, 1.5f32, -0.25f64, "héllo", [1u8, 2, 3].as_slice()),
        (vec![-1i32, 300], Some(9u16), None::<u16>, None::<u64>),
        (AssetId::from_uuid(ICON), [1.0f32, 0.5, 0.25, 1.0]),
    ))
    .unwrap();
    assert_eq!(bytes, expected);
}

#[test]
fn primitives_read_what_they_write() {
    let bytes = written(|w| {
        w.write_bool(false);
        w.write_i8(i8::MIN);
        w.write_u16(u16::MAX);
        w.write_i16(i16::MIN);
        w.write_u32(u32::MAX);
        w.write_i32(i32::MIN);
        w.write_u64(u64::MAX);
        w.write_i64(i64::MAX);
        w.write_f32(f32::MIN_POSITIVE);
        w.write_f64(f64::MAX);
        w.write_string("");
        w.write_bytes(&[0xFF]);
        w.write_asset_id(AssetId::from_uuid(ICON));
        w.write_color(Color::new(0.0, 0.25, 0.75, 1.0));
        w.write_entity(Entity::PLACEHOLDER).unwrap();
    });
    let decoded = read(&bytes, |r| {
        Ok((
            (
                r.read_bool()?,
                r.read_i8()?,
                r.read_u16()?,
                r.read_i16()?,
                r.read_u32()?,
                r.read_i32()?,
            ),
            (
                r.read_u64()?,
                r.read_i64()?,
                r.read_f32()?,
                r.read_f64()?,
                r.read_string()?,
                r.read_bytes()?,
            ),
            (r.read_asset_id()?, r.read_color()?, r.read_entity()?),
        ))
    })
    .unwrap();
    assert_eq!(
        decoded,
        (
            (false, i8::MIN, u16::MAX, i16::MIN, u32::MAX, i32::MIN),
            (
                u64::MAX,
                i64::MAX,
                f32::MIN_POSITIVE,
                f64::MAX,
                String::new(),
                vec![0xFF]
            ),
            (
                AssetId::from_uuid(ICON),
                Color::new(0.0, 0.25, 0.75, 1.0),
                Entity::PLACEHOLDER
            ),
        )
    );
}

#[test]
fn varints_keep_the_csharp_limits() {
    let u16 = |bytes: &[u8]| error(read(bytes, |r| r.read_u16()));
    assert_eq!(u16(&[0xFF, 0xFF, 0x04]), "u16 varint overflows its width");
    assert_eq!(u16(&[0x80, 0x80, 0x80]), "u16 varint exceeds the 3-byte limit");
    let u32 = error(read(&[0xFF, 0xFF, 0xFF, 0xFF, 0x10], |r| r.read_u32()));
    assert_eq!(u32, "u32 varint overflows its width");
    let mut u64 = [0xFF; 10];
    u64[9] = 0x02;
    assert_eq!(error(read(&u64, |r| r.read_u64())), "u64 varint overflows its width");
    assert_eq!(read(&[0xFF, 0xFF, 0x03], |r| r.read_u16()), Ok(u16::MAX));
}

#[test]
fn reads_reject_what_csharp_rejects() {
    assert_eq!(error(read(&[2], |r| r.read_bool())), "invalid bool byte 2");
    assert_eq!(error(read(&[3], |r| r.read_option_tag())), "invalid Option tag 3");
    assert_eq!(
        error(read(&[2, 0xC3, 0x28], |r| r.read_string())),
        "string is not UTF-8"
    );
    let mut uuid = vec![15];
    uuid.extend([0; 15]);
    assert_eq!(error(read(&uuid, |r| r.read_asset_id())), "a UUID is 16 bytes, not 15");
    assert_eq!(
        error(read(&[1, 0], |r| r.read_entity())),
        "network id 0 names no entity"
    );
    assert_eq!(
        error(read(&[5, 1], |r| r.read_bytes())),
        postcard::Error::DeserializeUnexpectedEnd.to_string()
    );
}

#[test]
fn nonempty_entities_require_a_map() {
    let entity = Entity::new(4, 1);
    let mut out = Vec::new();
    let sent = NetWriter::new(&mut out).write_entity(entity);
    assert_eq!(error(sent), NO_MAP);
    let received = error(read(&[1, 0x2A], |r| r.read_entity()));
    assert_eq!(received, NO_MAP);
}

const NO_MAP: &str = "no entity map for this payload";

thread_local! {
    /// What [`Packed::read`] saw as the bytes left, before and after reading.
    static SEEN: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// A codec whose bytes differ from its fields' serde form.
#[derive(Debug, Default, PartialEq, NetSerializable)]
struct Packed {
    level: u8,
    name: String,
}

impl NetSerializable for Packed {
    fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        if self.level == u8::MAX {
            return Err(NetError::Codec("level too high".into()));
        }
        w.write_u16(u16::from(self.level) << 8);
        w.write_string(&self.name);
        Ok(())
    }

    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetError> {
        let before = r.remaining();
        self.level = (r.read_u16()? >> 8) as u8;
        self.name = r.read_string()?;
        SEEN.set((before, r.remaining()));
        Ok(())
    }
}

/// A codec that drops every read error on the floor.
#[derive(Debug, Default, NetSerializable)]
struct Careless;

impl NetSerializable for Careless {
    fn write(&self, _: &mut NetWriter<'_>) -> Result<(), NetError> {
        Ok(())
    }

    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetError> {
        let _ = r.read_u64();
        Ok(())
    }
}

#[test]
fn values_travel_inline_with_no_length_prefix() {
    let packed = Packed {
        level: 3,
        name: "ab".into(),
    };
    let mut bytes = vec![7];
    encode_into(&packed, &mut bytes).unwrap();
    bytes.push(9);
    assert_eq!(bytes, [7, 0x80, 0x06, 2, b'a', b'b', 9]);
    let decoded: (u8, Packed, u8) = decode(&bytes).unwrap();
    assert_eq!(decoded, (7, packed, 9));
    assert_eq!(SEEN.get(), (6, 1));
}

#[test]
fn nested_readers_have_independent_cursors() {
    let mut r = NetReader::new(&[0x80, 0x06, 1, b'x', 0x80, 0x02, 0, 0xEE]);
    let first = Packed::decode(&mut r).unwrap();
    assert_eq!((first.level, SEEN.get()), (3, (8, 4)));
    let separate = decode::<Packed>(&[0x80, 0x06, 0]).unwrap();
    assert_eq!((separate.level, SEEN.get()), (3, (3, 0)));
    let second = Packed::decode(&mut r).unwrap();
    assert_eq!((second.level, SEEN.get()), (1, (4, 1)));
    assert_eq!(r.read_u8().unwrap(), 0xEE);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn the_input_error_wins_over_what_the_codec_returns() {
    let short = decode::<Packed>(&[0x80, 0x06, 4, b'a']).unwrap_err();
    assert!(short.to_string().contains("Hit the end of buffer"), "{short}");
    let swallowed = decode::<Careless>(&[0x80]).unwrap_err();
    assert!(swallowed.to_string().contains("Hit the end of buffer"), "{swallowed}");
    let invalid = decode::<Packed>(&[0x80, 0x06, 1, 0xFF]).unwrap_err();
    let custom = "string is not UTF-8";
    assert!(invalid.to_string().contains(custom), "{invalid}");
}

#[test]
fn write_errors_fail_the_encode() {
    let packed = Packed {
        level: u8::MAX,
        name: String::new(),
    };
    assert!(encode_into(&packed, &mut Vec::new()).is_err());
}

#[test]
fn declared_lengths_are_checked_before_decoding_elements() {
    use crate::core::codec::MAX_FRAME_PAYLOAD_BYTES;
    let count = |len| written(|w| w.write_seq_len(len));
    let limit = MAX_FRAME_PAYLOAD_BYTES;
    let too_long = decode::<Vec<u8>>(&count(limit + 1)).unwrap_err();
    assert_eq!(too_long.to_string(), "sequence length exceeds frame limit");
    let short = decode::<Vec<u8>>(&count(limit)).unwrap_err();
    assert_eq!(short.to_string(), postcard::Error::DeserializeUnexpectedEnd.to_string());
    let too_large = decode::<u8>(&vec![0; limit + 1]).unwrap_err();
    assert_eq!(too_large.to_string(), "payload exceeds frame limit");
    let trailing = decode::<u8>(&vec![0; limit]).unwrap_err();
    assert_eq!(trailing.to_string(), "trailing bytes in network payload");
}

#[test]
fn fixed_arrays_and_nested_lists_keep_postcard_field_order() {
    let values = [vec![Some(256_u16), None], vec![], vec![Some(11)]];
    let bytes = postcard::to_allocvec(&values).unwrap();
    assert_eq!(crate::core::wire::encode(&values).unwrap(), bytes);
    assert_eq!(decode::<[Vec<Option<u16>>; 3]>(&bytes).unwrap(), values);
    assert!(decode::<[Vec<Option<u16>>; 4]>(&bytes).is_err());
}

#[test]
fn siblings_do_not_consume_the_next_values_depth_budget() {
    #[derive(Debug, PartialEq, crate::NetMessage)]
    struct Tree(Vec<Tree>);
    let chain = |depth| (1..depth).fold(Tree(vec![]), |child, _| Tree(vec![child]));
    let depth = crate::core::wire::MAX_RECURSION_DEPTH;
    let siblings = Tree(vec![chain(depth - 1), chain(depth - 1)]);
    let bytes = crate::core::wire::encode(&siblings).unwrap();
    assert_eq!(decode::<Tree>(&bytes).unwrap(), siblings);
    let err = crate::core::wire::encode(&chain(depth + 1)).unwrap_err();
    let mut nested = vec![1; depth];
    nested.push(0);
    assert_eq!(decode::<Tree>(&nested).unwrap_err(), err);
    assert!(err.to_string().contains("nests deeper"));
}
