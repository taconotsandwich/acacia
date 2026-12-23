use super::*;
use quote::quote;

#[test]
fn this_crate_names_the_zone_crate_not_the_facade() {
    assert_eq!(
        ZONE.to_token_stream().to_string(),
        quote!(::acacia_zone::__private).to_string()
    );
}
