use super::*;
use quote::quote;

#[test]
fn replication_requires_a_script_and_a_known_policy() {
    assert!(DataInput::parse(
        TokenStream::new(),
        quote! {
            struct Asset { #[replicated] health: i32 }
        }
    )
    .is_err());
    for marker in [
        quote!(#[replicated(unknown)]),
        quote!(#[replicated(interpolate, interpolate)]),
        quote!(#[replicated(predict, predict)]),
        quote!(#[replicated] #[replicated]),
    ] {
        assert!(ScriptInput::parse(
            TokenStream::new(),
            quote! {
                struct Player { #marker health: i32 }
            }
        )
        .is_err());
    }
}

#[test]
fn reserved_script_metadata_field_is_rejected() {
    let result = ScriptInput::parse(
        TokenStream::new(),
        quote! {
            struct BadScript {
                #[field]
                __acacia: bool,
            }
        },
    );
    let error = match result {
        Err(error) => error,
        Ok(_) => panic!("reserved metadata field must fail"),
    };

    assert!(error.to_string().contains("reserved `__acacia`"));
}

#[test]
fn data_arguments_are_rejected() {
    for attr in [
        quote!(access(read(Position))),
        quote!(execution_order(1)),
        quote!(unknown),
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
            "#[data] takes no arguments: a data type declares no access and runs in no stage"
        );
    }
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
