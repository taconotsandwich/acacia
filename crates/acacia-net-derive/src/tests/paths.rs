use super::*;
use quote::quote;

#[test]
fn this_crate_names_the_engine_crates_not_the_facade() {
    assert_eq!(
        NET.to_token_stream().to_string(),
        quote!(::acacia_net::__private).to_string()
    );
    assert_eq!(
        SCRIPT_API.to_token_stream().to_string(),
        quote!(::acacia_script_rs::__private).to_string()
    );
}
