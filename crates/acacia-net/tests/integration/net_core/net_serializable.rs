//! A Rust `NetSerializable` reads and writes the bytes a C# `INetSerializable`
//! writes. The C# suite authors the fixture
//! (`dotnet/Acacia/Engine/Tests/NetworkingWireFormTests.NetSerializable.cs`)
//! through every `NetWriter` primitive; [`Packed`] mirrors that codec.

use std::cell::Cell;

use acacia_core::{AssetId, Entity};
use acacia_net::core::codec::{decode_bounded, encode_bounded_str};
use acacia_net::replication::NetworkEntityId;
use acacia_net::rpc::net_serializable::{NetCodecError, NetReader, NetSerializable, NetWriter};
use acacia_net::rpc::wire::{
    Color, EntityRef, NetWire, decode_with_entities, encode_with_entities, rpc_signature_id,
    rpc_signature_text,
};
use uuid::Uuid;

const BEFORE: u8 = 0xA5;
const AFTER: u8 = 0x5A;

thread_local! {
    /// What [`NetReader::remaining`] said as [`Packed::read`] began.
    static REMAINING_AT_READ: Cell<usize> = const { Cell::new(0) };
}

/// C# `NetworkingWireFormTests.Packed`, field for field.
#[derive(Debug, Default, Clone, PartialEq, NetSerializable)]
#[net_serializable(name = "Game.Packed")]
struct Packed {
    flag: bool,
    small: u8,
    tiny: i8,
    short: u16,
    signed_short: i16,
    word: u32,
    signed_word: i32,
    long: u64,
    signed_long: i64,
    single: f32,
    double: f64,
    text: String,
    bytes: Vec<u8>,
    numbers: Vec<i32>,
    present: Option<u16>,
    absent: Option<u16>,
    target: EntityRef,
    icon: AssetId,
    tint: Color,
}

impl NetSerializable for Packed {
    fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetCodecError> {
        w.bool(self.flag);
        w.u8(self.small);
        w.i8(self.tiny);
        w.u16(self.short);
        w.i16(self.signed_short);
        w.u32(self.word);
        w.i32(self.signed_word);
        w.u64(self.long);
        w.i64(self.signed_long);
        w.f32(self.single);
        w.f64(self.double);
        w.string(&self.text);
        w.bytes(&self.bytes);
        w.seq_len(self.numbers.len());
        for number in &self.numbers {
            w.i32(*number);
        }
        for option in [self.present, self.absent] {
            w.option_tag(option.is_some());
            if let Some(value) = option {
                w.u16(value);
            }
        }
        w.entity_ref(self.target)?;
        w.asset_id(self.icon);
        w.color(self.tint);
        Ok(())
    }

    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetCodecError> {
        REMAINING_AT_READ.set(r.remaining());
        self.flag = r.bool()?;
        self.small = r.u8()?;
        self.tiny = r.i8()?;
        self.short = r.u16()?;
        self.signed_short = r.i16()?;
        self.word = r.u32()?;
        self.signed_word = r.i32()?;
        self.long = r.u64()?;
        self.signed_long = r.i64()?;
        self.single = r.f32()?;
        self.double = r.f64()?;
        self.text = r.string()?;
        self.bytes = r.bytes()?;
        let count = r.seq_len()?;
        if count > r.remaining() {
            return Err(NetCodecError::new("more numbers than bytes left"));
        }
        self.numbers = (0..count).map(|_| r.i32()).collect::<Result<_, _>>()?;
        let mut option = || -> Result<Option<u16>, NetCodecError> {
            Ok(if r.option_tag()? {
                Some(r.u16()?)
            } else {
                None
            })
        };
        self.present = option()?;
        self.absent = option()?;
        self.target = r.entity_ref()?;
        self.icon = r.asset_id()?;
        self.tint = r.color()?;
        Ok(())
    }
}

/// C# `Game.Versioned` from the generator test, by name alone.
#[derive(Default, NetSerializable)]
#[net_serializable(name = "Game.Versioned")]
struct Versioned;

impl NetSerializable for Versioned {
    fn write(&self, _: &mut NetWriter<'_>) -> Result<(), NetCodecError> {
        Ok(())
    }

    fn read(&mut self, _: &mut NetReader<'_>) -> Result<(), NetCodecError> {
        Ok(())
    }
}

/// An RPC argument whose codec writes one entity.
#[derive(Debug, Default, PartialEq, NetSerializable)]
struct Target(EntityRef);

impl NetSerializable for Target {
    fn write(&self, w: &mut NetWriter<'_>) -> Result<(), NetCodecError> {
        w.entity_ref(self.0)
    }

    fn read(&mut self, r: &mut NetReader<'_>) -> Result<(), NetCodecError> {
        self.0 = r.entity_ref()?;
        Ok(())
    }
}

fn sample() -> Packed {
    Packed {
        flag: true,
        small: 200,
        tiny: -5,
        short: 60_000,
        signed_short: -300,
        word: 70_000,
        signed_word: -123_456,
        long: u64::MAX,
        signed_long: i64::MIN,
        single: 1.5,
        double: -0.25,
        text: "héllo".into(),
        bytes: vec![1, 2, 3],
        numbers: vec![-1, 2, 300],
        present: Some(9),
        absent: None,
        target: EntityRef(None),
        icon: AssetId::from_uuid(Uuid::from_u128(0x5f0c_1e2d_3b4a_4c5d_8e6f_7081_92a3_b4c5)),
        tint: Color([1.0, 0.5, 0.25, 1.0]),
    }
}

/// The fixture the C# suite writes; this suite only reads it.
fn fixture() -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/net/netserializable.bin");
    std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; author it from the C# suite with \
             ACACIA_UPDATE_SERIALIZATION_FIXTURES=1",
            path.display()
        )
    })
}

#[test]
fn reads_and_writes_the_csharp_fixture() {
    let fixture = fixture();
    let decoded: (u8, Packed, u8) = decode_bounded(&fixture).unwrap();
    assert_eq!(decoded, (BEFORE, sample(), AFTER));
    assert_eq!(REMAINING_AT_READ.get(), fixture.len() - 1);
    assert_eq!(
        encode_bounded_str(&(BEFORE, sample(), AFTER)).unwrap(),
        fixture
    );
}

#[test]
fn a_short_fixture_fails_to_read() {
    let fixture = fixture();
    let short = &fixture[..fixture.len() - 2];
    assert!(decode_bounded::<(u8, Packed)>(short).is_err());
}

#[test]
fn entities_travel_by_network_id_as_rpc_arguments() {
    let entity = Entity::new(4, 1);
    let mut bytes = Vec::new();
    encode_with_entities(&Target(EntityRef(Some(entity))), &mut bytes, |named| {
        assert_eq!(named, entity);
        Ok(NetworkEntityId::new(42))
    })
    .unwrap();
    assert_eq!(bytes, [0x01, 0x2A]);
    assert!(encode_bounded_str(&Target(EntityRef(Some(entity)))).is_err());

    let received = decode_with_entities::<Target>(&bytes, |id| {
        assert_eq!(Some(id), NetworkEntityId::new(42));
        Ok(Some(entity))
    });
    assert_eq!(received.unwrap(), Target(EntityRef(Some(entity))));
}

#[test]
fn the_signature_hashes_as_the_csharp_generator_does() {
    // SourceGeneratorTests.NetworkingCustom.NetSerializableTypesUseTheirOwnCodecFirst
    // names these arguments; the C# NetSerializable fixture test pins the
    // same hash from the generator's XxHash3.
    let arguments = [Packed::shape(), Vec::<Versioned>::shape()];
    assert_eq!(
        rpc_signature_text(&arguments),
        "acacia.rpc:netserializable<Game.Packed>,seq<netserializable<Game.Versioned>>"
    );
    assert_eq!(rpc_signature_id(&arguments), 0x98E3_E408_80BE_F614);
    assert_eq!(
        rpc_signature_text(&[Option::<Target>::shape()]),
        concat!(
            "acacia.rpc:option<netserializable<",
            module_path!(),
            "::Target>>"
        )
    );
}
