#[cfg(not(feature = "std"))]
use crate::test_prelude::*;

use super::*;

#[test]
fn separators_state_the_convention() {
    assert_eq!(RUST_PATH_SEPARATOR, "::");
    assert_eq!(CS_PATH_SEPARATOR, ".");
}

#[test]
fn from_parts_formats_and_validates() {
    let name = ScriptName::from_parts("my_game", "Player").unwrap();
    assert_eq!(name.as_str(), "my_game::Player");
    assert_eq!(name.to_string(), "my_game::Player");
}

#[test]
fn parse_accepts_well_formed_names() {
    for good in [
        "my_game::Player",
        "acacia_script_rs::Knob",
        "_priv::_Type2",
        "a::B",
        "crate0::Type9Name",
    ] {
        assert!(ScriptName::parse(good).is_ok(), "should accept {good}");
    }
}

#[test]
fn parse_rejects_empty() {
    assert_eq!(ScriptName::parse(""), Err(ScriptNameError::Empty));
}

#[test]
fn parse_rejects_cs_separator() {
    assert_eq!(
        ScriptName::parse("MyGame.Player"),
        Err(ScriptNameError::CsSeparator)
    );
}

#[test]
fn parse_accepts_a_global_namespace_name() {
    // A C# type in the global namespace is named by its identifier alone.
    let name = ScriptName::parse("Player").unwrap();
    assert_eq!(name.as_str(), "Player");
    assert_eq!(name.type_id(), ScriptTypeId::from_name("Player"));
}

#[test]
fn parse_rejects_more_than_two_segments() {
    assert_eq!(
        ScriptName::parse("a::b::c"),
        Err(ScriptNameError::TooManySegments { found: 3 })
    );
}

#[test]
fn parse_rust_requires_the_crate_segment() {
    assert_eq!(
        ScriptName::parse_rust("Player"),
        Err(ScriptNameError::MissingCrate)
    );
    assert_eq!(
        ScriptName::parse_rust("my_game::Player").unwrap().as_str(),
        "my_game::Player"
    );
    assert_eq!(
        ScriptName::parse_rust("MyGame.Player"),
        Err(ScriptNameError::CsSeparator)
    );
}

#[test]
fn parse_rejects_bad_identifiers() {
    for (bad, seg) in [
        ("1crate::Player", "1crate"),
        ("my crate::Player", "my crate"),
        ("my_game::9Player", "9Player"),
        ("my_game::", ""),
        ("::Player", ""),
    ] {
        assert_eq!(
            ScriptName::parse(bad),
            Err(ScriptNameError::InvalidSegment {
                segment: seg.to_owned()
            }),
            "should reject {bad}"
        );
    }
}

#[test]
fn type_id_funnels_through_shared_path() {
    // Parity: the id a `ScriptName` produces is exactly what the canonical
    // scripting-core path yields for the same raw name string. That path is
    // itself frozen to `xxh64(name, 0)` by scripting-core's own test, so
    // this establishes shared-hash-space parity end to end.
    let name = ScriptName::from_parts("my_game", "Player").unwrap();
    assert_eq!(name.type_id(), ScriptTypeId::from_name("my_game::Player"));
}

#[test]
fn type_id_is_deterministic_and_name_sensitive() {
    let a = ScriptName::parse("my_game::Player").unwrap();
    let a_again = ScriptName::parse("my_game::Player").unwrap();
    let b = ScriptName::parse("my_game::Enemy").unwrap();
    assert_eq!(a.type_id(), a_again.type_id());
    assert_ne!(a.type_id(), b.type_id());
}

#[test]
fn rust_and_cs_names_do_not_collide() {
    // "the same" logical type, different front-ends -> different ids,
    // because the hashed byte strings differ.
    let rust = ScriptName::parse("my_game::Player").unwrap().type_id();
    let cs = ScriptTypeId::from_name("my_game.Player");
    assert_ne!(rust, cs);
}
