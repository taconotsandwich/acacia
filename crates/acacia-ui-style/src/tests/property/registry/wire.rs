use super::id_tests::PINNED;
use super::*;

/// The bytes of one stored declaration.
fn stored(declaration: &CssProperty) -> Vec<u8> {
    postcard::to_allocvec(declaration).expect("a declaration encodes")
}

#[test]
fn a_stored_declaration_starts_with_its_property_identifier() {
    for (id, name, value) in PINNED {
        let declaration = descriptor_by_name(name)
            .expect("a pinned longhand has a descriptor")
            .parse_value(value)
            .expect("a pinned value parses");
        let bytes = stored(&declaration);
        let (read, _payload): (u32, _) =
            postcard::take_from_bytes(&bytes).expect("the bytes start with an identifier");

        assert_eq!(read, *id, "{name} is stored under its own identifier");
        assert_eq!(
            postcard::from_bytes::<CssProperty>(&bytes).as_ref(),
            Ok(&declaration),
            "{name}: {value} reads back as written"
        );
    }
}

#[test]
fn an_identifier_no_longhand_carries_is_refused() {
    let unassigned = 3_u32;
    assert!(descriptor(UiPropertyId::new(unassigned)).is_none());
    let bytes = postcard::to_allocvec(&(unassigned, 0_u8)).expect("the pair encodes");

    let error = postcard::from_bytes::<CssProperty>(&bytes)
        .expect_err("bytes naming an unassigned identifier are not a declaration");
    assert!(matches!(error, postcard::Error::SerdeDeCustom));
}

#[test]
fn every_longhand_stores_its_initial_value() {
    for descriptor in longhands() {
        let declaration = descriptor
            .parse_value(descriptor.initial())
            .expect("an initial value parses");
        assert_eq!(
            postcard::from_bytes::<CssProperty>(&stored(&declaration)),
            Ok(declaration),
            "{} reads back its initial value",
            descriptor.name()
        );
    }
}
