use std::cell::Cell;

use acacia_core::Entity;
use serde::{Deserialize, Serialize};

use super::*;
use crate::core::codec::{decode_bounded, encode_bounded_value, take_bounded_value};

const ICON: Uuid = Uuid::from_u128(0x5f0c_1e2d_3b4a_4c5d_8e6f_7081_92a3_b4c5);

fn written(write: impl FnOnce(&mut NetWriter<'_>)) -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut NetWriter::new(&mut out));
    out
}

fn read<T>(
    bytes: &[u8],
    read: impl FnOnce(&mut NetReader<'_>) -> Result<T, NetCodecError>,
) -> Result<T, NetCodecError> {
    let mut bytes = bytes.iter().copied();
    let mut pull = || bytes.next().ok_or_else(|| NetCodecError::new("short"));
    read(&mut NetReader::new(&mut pull))
}

fn error<T: fmt::Debug>(result: Result<T, NetCodecError>) -> String {
    result.unwrap_err().to_string()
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
        w.write_entity_ref(EntityRef(None)).unwrap();
        w.write_asset_id(AssetId::from_uuid(ICON));
        w.write_color(Color([1.0, 0.5, 0.25, 1.0]));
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
        w.write_color(Color([0.0, 0.25, 0.75, 1.0]));
        w.write_entity_ref(EntityRef(None)).unwrap();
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
            (r.read_asset_id()?, r.read_color()?, r.read_entity_ref()?),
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
            (AssetId::from_uuid(ICON), Color([0.0, 0.25, 0.75, 1.0]), EntityRef(None)),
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
        error(read(&[1, 0], |r| r.read_entity_ref())),
        "network id 0 names no entity"
    );
    assert_eq!(error(read(&[5, 1], |r| r.read_bytes())), "short");
}

#[test]
fn entity_refs_need_an_rpc_pass() {
    let entity = EntityRef(Some(Entity::new(4, 1)));
    let mut out = Vec::new();
    let sent = NetWriter::new(&mut out).write_entity_ref(entity);
    assert_eq!(sent.unwrap_err().to_string(), OUTSIDE_PASS);
    let received = error(read(&[1, 0x2A], |r| r.read_entity_ref()));
    assert_eq!(received, OUTSIDE_PASS);
}

const OUTSIDE_PASS: &str = "an EntityRef is encoded and decoded only as an RPC argument";

thread_local! {
    /// What [`Packed::read`] saw as the bytes left, before and after reading.
    static SEEN: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// A codec whose bytes differ from its fields' serde form.
#[derive(Debug, Default, PartialEq)]
struct Packed {
    level: u8,
    name: String,
}

impl NetSerializable for Packed {
    fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetCodecError> {
        if self.level == u8::MAX {
            return Err(NetCodecError::new("level too high"));
        }
        w.write_u16(u16::from(self.level) << 8);
        w.write_string(&self.name);
        Ok(())
    }

    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetCodecError> {
        let before = r.remaining();
        self.level = (r.read_u16()? >> 8) as u8;
        self.name = r.read_string()?;
        SEEN.set((before, r.remaining()));
        Ok(())
    }
}

impl Serialize for Packed {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for Packed {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize(deserializer)
    }
}

/// A codec that drops every read error on the floor.
#[derive(Debug, Default)]
struct Careless;

impl NetSerializable for Careless {
    fn write(&self, _: &mut NetWriter<'_>) -> Result<(), NetCodecError> {
        Ok(())
    }

    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetCodecError> {
        let _ = r.read_u64();
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Careless {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize(deserializer)
    }
}

#[test]
fn values_travel_inline_with_no_length_prefix() {
    let packed = Packed {
        level: 3,
        name: "ab".into(),
    };
    let bytes = encode_bounded_value(&(7u8, &packed, 9u8)).unwrap();
    assert_eq!(bytes, [7, 0x80, 0x06, 2, b'a', b'b', 9]);
    let decoded: (u8, Packed, u8) = decode_bounded(&bytes).unwrap();
    assert_eq!(decoded, (7, packed, 9));
    assert_eq!(SEEN.get(), (6, 1));
}

#[test]
fn remaining_follows_the_tracked_cursor_and_is_zero_outside_it() {
    let mut cursor: &[u8] = &[0x80, 0x06, 1, b'x', 0x80, 0x02, 0, 0xEE];
    let first: Packed = take_bounded_value(&mut cursor).unwrap();
    assert_eq!((first.level, SEEN.get()), (3, (8, 4)));
    let second: Packed = take_bounded_value(&mut cursor).unwrap();
    assert_eq!((second.level, SEEN.get()), (1, (4, 1)));
    assert_eq!(cursor, [0xEE]);
    assert_eq!(crate::core::codec::decode_remaining(), 0);

    let untracked: Packed = postcard::from_bytes(&[0x80, 0x06, 0]).unwrap();
    assert_eq!((untracked.level, SEEN.get()), (3, (0, 0)));
}

#[test]
fn the_input_error_wins_over_what_the_codec_returns() {
    let short = decode_bounded::<Packed>(&[0x80, 0x06, 4, b'a']).unwrap_err();
    assert!(short.to_string().contains("Hit the end of buffer"), "{short}");
    let swallowed = decode_bounded::<Careless>(&[0x80]).unwrap_err();
    assert!(swallowed.to_string().contains("Hit the end of buffer"), "{swallowed}");
    // Postcard keeps no text for a codec's own error.
    let invalid = decode_bounded::<Packed>(&[0x80, 0x06, 1, 0xFF]).unwrap_err();
    let custom = postcard::Error::SerdeDeCustom.to_string();
    assert!(invalid.to_string().contains(&custom), "{invalid}");
}

#[test]
fn write_errors_fail_the_encode() {
    let packed = Packed {
        level: u8::MAX,
        name: String::new(),
    };
    assert!(encode_bounded_value(&packed).is_err());
}
