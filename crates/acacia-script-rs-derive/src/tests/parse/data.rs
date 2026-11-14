//! `#[data]` arguments and shapes.

use super::*;
use quote::quote;

#[test]
fn data_arguments_are_rejected() {
    for attr in [
        quote!(access(read(Position))),
        quote!(execution_order(1)),
        quote!(unknown),
        quote!(name),
    ] {
        let result = DataInput::parse(
            attr,
            quote!(
                struct Asset;
            ),
        );
        let error = match result {
            Err(error) => error,
            Ok(_) => panic!("#[data] arguments must fail"),
        };
        assert_eq!(
            error.to_string(),
            "#[data] takes only `name = \"..\"`: a data type declares no access and runs in no \
             stage"
        );
    }
}

#[test]
fn a_data_name_is_a_dotted_type_name() {
    let parse = |attr: TokenStream| {
        DataInput::parse(
            attr,
            quote!(
                struct Asset;
            ),
        )
    };
    let named = parse(quote!(name = "Game.Items.Weapon")).expect("a dotted name parses");
    assert_eq!(named.name.expect("named").value(), "Game.Items.Weapon");
    assert!(parse(TokenStream::new()).expect("no name").name.is_none());
    for attr in [
        quote!(name = "game::Weapon"),
        quote!(name = ""),
        quote!(name = "Game..Weapon"),
        quote!(name = "Game.1Weapon"),
        quote!(name = 3),
    ] {
        let error = parse(attr).err().expect("an undotted name fails");
        assert_eq!(
            error.to_string(),
            "a data type's `name` is a dotted type name, as `Game.Items.Weapon`"
        );
    }
    let error = parse(quote!(name = "A.B", name = "A.C"))
        .err()
        .expect("a second name fails");
    assert_eq!(error.to_string(), "duplicate `name`");
}

#[test]
fn generic_data_type_reports_a_data_specific_reason() {
    let result = DataInput::parse(
        TokenStream::new(),
        quote!(
            struct Asset<T>(T);
        ),
    );
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("generic #[data] must fail"),
    };

    assert!(error.to_string().contains("#[data]"));
    assert!(error.to_string().contains("one concrete layout"));
    assert!(!error.to_string().contains("blob column"));
}
