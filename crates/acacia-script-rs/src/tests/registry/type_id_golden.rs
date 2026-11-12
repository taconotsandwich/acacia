//! Golden `ScriptTypeId` hashes: the cross-language identity contract.
//!
//! A script's id is `xxh64(name, 0)` over the UTF-8 bytes of its name, taken
//! through the one canonical path,
//! [`acacia_scripting_core::ScriptTypeId::from_name`]. Rust scripts hash
//! `<crate>::<TypeIdent>`; C# types hash their canonical name
//! (`GeneratorTypes.CanonicalName`): `Namespace.TypeName`, or the bare
//! `TypeName` in the global namespace. The two front-ends share a single hash space, so a
//! Rust host and a C# assembly agree on ids only while both sides hash exactly
//! these bytes with exactly this function and seed.
//!
//! The C# half of the contract lives in the source generator: the seed-0
//! xxHash64 implementation in `dotnet/Acacia/SourceGenerator/XxHash64.cs` and
//! `GeneratorTypes.TypeId` in `dotnet/Acacia/SourceGenerator/GeneratorTypes.cs`,
//! which every generator that emits a type id calls.
//!
//! Every literal below is a wire value, not an implementation detail. A
//! failure here means the Rust side stopped producing the ids the C# generator
//! emits, and the fix is on the Rust side. These numbers must never be updated
//! on their own: changing one is a cross-language break that has to change the
//! C# generator in the same commit and migrate every already-shipped id. The
//! empty name is pinned as a bare-hash anchor - it exercises no naming rule,
//! so it moves only if the hash function or its seed changed underneath us.

use acacia_scripting_core::ScriptTypeId;

use crate::identity::{ScriptName, ScriptNameError};

/// A pinned name and the id its bytes hash to.
struct Golden {
    /// The exact string handed to [`ScriptTypeId::from_name`].
    name: &'static str,
    /// The pinned id.
    id: u64,
}

/// Every pinned name in the shared hash space: Rust script names, C# script
/// names, and the empty-string anchor.
const GOLDEN: &[Golden] = &[
    // The bare-hash anchor: xxh64 of zero bytes with seed 0.
    Golden {
        name: "",
        id: 0xEF46_DB37_51D8_E999,
    },
    // Rust script names, as the derive macro formats them. The first three are
    // the names the rest of the registry tests already register.
    Golden {
        name: "test_game::Mover",
        id: 0x2E12_492B_6FBE_79FF,
    },
    Golden {
        name: "test_game::WeaponData",
        id: 0x8DB1_FBA5_1525_CB22,
    },
    Golden {
        name: "mygame::settings",
        id: 0x4FE7_5035_595F_4305,
    },
    Golden {
        name: "my_game::Player",
        id: 0xA0F3_7483_40AD_9B0A,
    },
    Golden {
        name: "acacia_script_rs::Knob",
        id: 0x338F_DE0F_DE5A_7DB6,
    },
    Golden {
        name: "_priv::_Type2",
        id: 0x5142_4F0F_40FB_7383,
    },
    // A `#[script]` declared in a nested module (`tests/plugin/shadowing.rs`):
    // the module path is dropped, only the crate segment and identifier stay.
    Golden {
        name: "plugin::Probe",
        id: 0xEEA9_2EB0_D76B_1EEF,
    },
    // C# script names, hashed straight through `from_name` the way the source
    // generator hashes a fully-qualified type name.
    Golden {
        name: "MyGame.Player",
        id: 0x309F_3C4F_4154_4003,
    },
    Golden {
        name: "TestGame.Mover",
        id: 0x1AC2_040E_48C6_9DF1,
    },
    Golden {
        name: "MyGame.Gameplay.Player",
        id: 0x1CAD_CD16_870C_9774,
    },
    // Names the C# generators emit per type shape, pinned with the same ids in
    // `dotnet/Acacia/Engine/Tests/SourceGeneratorTests.TypeIdPins.cs` and
    // `SourceGeneratorTests.TypeIdShapes.cs`. Every site spells a type by its
    // canonical name: no `global::`, CLR names (`System.Int32`), closed generic
    // arguments joined by `,` without spaces, nested types joined with `.`,
    // keyword escapes dropped (`@class` is `class`). Nested and generic scripts
    // are rejected and get no id.
    Golden {
        name: "TypeIdGame.Owner",
        id: 0x39DB_3C66_1087_CFBA,
    },
    Golden {
        name: "GlobalScript",
        id: 0x695D_2C7A_969B_8124,
    },
    Golden {
        name: "TypeIdGame.TopAbility",
        id: 0x6461_14B8_123A_B2D7,
    },
    Golden {
        name: "TypeIdGame.Shelf.NestedAbility",
        id: 0x1119_81BF_F1D1_BCBF,
    },
    Golden {
        name: "GlobalAbility",
        id: 0x0D25_0CCB_8CD9_70DA,
    },
    Golden {
        name: "TypeIdGame.Box<System.Int32>",
        id: 0x4F7D_715B_1675_9F1E,
    },
    Golden {
        name: "TypeIdGame.Box<System.Collections.Generic.List<System.Int32>>",
        id: 0x0B2D_9CEA_F458_CB4E,
    },
    Golden {
        name: "TypeIdGame.Outer<System.Int32>.Inner<System.Int64>",
        id: 0x6D68_AC87_AC4C_B94A,
    },
    Golden {
        name: "TypeIdData.TopData",
        id: 0xCDAE_1343_D5B7_B270,
    },
    Golden {
        name: "TypeIdData.Armory.Blade",
        id: 0x9FCA_8325_3DB0_CB39,
    },
    Golden {
        name: "GlobalData",
        id: 0xB1A4_7F76_6C9A_0658,
    },
    Golden {
        name: "Shapes.Pair<System.Int32,System.String>",
        id: 0xE21A_17AE_EF25_91EE,
    },
    Golden {
        name: "Shapes.Outer.Ability",
        id: 0x8C4D_21E6_B32D_F95F,
    },
    Golden {
        name: "Shapes.class",
        id: 0x208E_7E97_4426_98C5,
    },
    Golden {
        name: "ShapeScript",
        id: 0x4DA9_981D_5C19_29E9,
    },
];

/// The Rust-form names above, split the way the derive macro splits them:
/// `(crate segment, type identifier, joined name)`.
const RUST_PARTS: &[(&str, &str, &str)] = &[
    ("test_game", "Mover", "test_game::Mover"),
    ("test_game", "WeaponData", "test_game::WeaponData"),
    ("mygame", "settings", "mygame::settings"),
    ("my_game", "Player", "my_game::Player"),
    ("acacia_script_rs", "Knob", "acacia_script_rs::Knob"),
    ("_priv", "_Type2", "_priv::_Type2"),
    ("plugin", "Probe", "plugin::Probe"),
];

/// The C#-form names above. `ScriptName` must reject every one of them: a `.`
/// name is never a Rust script name, only a foreign inhabitant of the same
/// hash space.
const CS_NAMES: &[&str] = &["MyGame.Player", "TestGame.Mover", "MyGame.Gameplay.Player"];

/// C# generator names with a namespace, with what [`ScriptName::parse`]
/// makes of them.
const CS_GENERATED: &[(&str, ScriptNameError)] = &[
    ("TypeIdGame.Owner", ScriptNameError::CsSeparator),
    ("TypeIdGame.TopAbility", ScriptNameError::CsSeparator),
    (
        "TypeIdGame.Shelf.NestedAbility",
        ScriptNameError::CsSeparator,
    ),
    ("TypeIdGame.Box<System.Int32>", ScriptNameError::CsSeparator),
    (
        "TypeIdGame.Box<System.Collections.Generic.List<System.Int32>>",
        ScriptNameError::CsSeparator,
    ),
    (
        "TypeIdGame.Outer<System.Int32>.Inner<System.Int64>",
        ScriptNameError::CsSeparator,
    ),
    ("TypeIdData.TopData", ScriptNameError::CsSeparator),
    ("TypeIdData.Armory.Blade", ScriptNameError::CsSeparator),
    (
        "Shapes.Pair<System.Int32,System.String>",
        ScriptNameError::CsSeparator,
    ),
    ("Shapes.Outer.Ability", ScriptNameError::CsSeparator),
    ("Shapes.class", ScriptNameError::CsSeparator),
];

/// C# generator names in the global namespace: one identifier, which
/// [`ScriptName::parse`] accepts with the id the C# generator emits.
const CS_GLOBAL: &[&str] = &["GlobalScript", "GlobalAbility", "GlobalData", "ShapeScript"];

/// Rust and C# spellings of one logical type. Distinct byte strings, so
/// distinct ids - the two front-ends never collide over "the same" type.
const CROSS_LANGUAGE_PAIRS: &[(&str, &str)] = &[
    ("my_game::Player", "MyGame.Player"),
    ("test_game::Mover", "TestGame.Mover"),
];

/// The pinned id for `name`, or a panic if the name is not in the table.
fn pinned(name: &str) -> u64 {
    for entry in GOLDEN {
        if entry.name == name {
            return entry.id;
        }
    }
    panic!("{name:?} is not in the golden table");
}

#[test]
fn from_name_matches_every_pinned_id() {
    for entry in GOLDEN {
        assert_eq!(
            ScriptTypeId::from_name(entry.name).0,
            entry.id,
            "{:?} no longer hashes to its pinned id",
            entry.name
        );
    }
}

#[test]
fn empty_name_anchors_the_hash_space() {
    assert_eq!(ScriptTypeId::from_name("").0, 0xEF46_DB37_51D8_E999);
    // An anchor for the hash only: it is not a legal script name.
    assert_eq!(ScriptName::parse("").unwrap_err(), ScriptNameError::Empty);
}

#[test]
fn derived_rust_names_match_their_pinned_ids() {
    for (crate_name, type_ident, name) in RUST_PARTS {
        let expected = pinned(name);
        let from_parts = ScriptName::from_parts(crate_name, type_ident).unwrap();
        assert_eq!(from_parts.as_str(), *name);
        assert_eq!(from_parts.type_id().0, expected, "from_parts {name:?}");

        let parsed = ScriptName::parse(name).unwrap();
        assert_eq!(parsed.type_id().0, expected, "parse {name:?}");
    }
}

#[test]
fn cs_names_hash_here_but_never_parse_as_rust_names() {
    for name in CS_NAMES {
        assert_eq!(ScriptTypeId::from_name(name).0, pinned(name), "{name:?}");
        assert_eq!(
            ScriptName::parse(name).unwrap_err(),
            ScriptNameError::CsSeparator,
            "{name:?}"
        );
    }
}

#[test]
fn cs_generated_names_hash_here_and_parse_as_pinned() {
    for (name, error) in CS_GENERATED {
        assert_eq!(ScriptTypeId::from_name(name).0, pinned(name), "{name:?}");
        assert_eq!(&ScriptName::parse(name).unwrap_err(), error, "{name:?}");
    }
}

#[test]
fn cs_global_names_parse_with_their_pinned_ids() {
    for name in CS_GLOBAL {
        let parsed = ScriptName::parse(name).unwrap();
        assert_eq!(parsed.as_str(), *name);
        assert_eq!(parsed.type_id().0, pinned(name), "{name:?}");
    }
}

#[test]
fn rust_and_cs_forms_of_one_type_differ() {
    for (rust_name, cs_name) in CROSS_LANGUAGE_PAIRS {
        let rust_id = pinned(rust_name);
        let cs_id = pinned(cs_name);
        assert_eq!(ScriptTypeId::from_name(rust_name).0, rust_id);
        assert_eq!(ScriptTypeId::from_name(cs_name).0, cs_id);
        assert_ne!(rust_id, cs_id, "{rust_name:?} and {cs_name:?} collide");
    }
}

#[test]
fn every_pinned_id_is_distinct() {
    for (index, left) in GOLDEN.iter().enumerate() {
        for right in &GOLDEN[index + 1..] {
            assert_ne!(
                left.id, right.id,
                "{:?} and {:?} share an id",
                left.name, right.name
            );
        }
    }
}
