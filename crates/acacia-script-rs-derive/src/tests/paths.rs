use super::*;
use quote::quote;

#[test]
fn this_crate_names_the_engine_crates_not_the_facade() {
    assert_eq!(
        SCRIPT_API.to_token_stream().to_string(),
        quote!(::acacia_script_rs::__private).to_string()
    );
    assert_eq!(
        EDITOR_API.to_token_stream().to_string(),
        quote!(::acacia_editor_rs::__private).to_string()
    );
}
