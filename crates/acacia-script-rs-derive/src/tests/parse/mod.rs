use super::*;
use quote::quote;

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
