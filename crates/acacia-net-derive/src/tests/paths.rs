use super::*;

#[test]
fn a_crate_naming_the_facade_expands_through_it() {
    assert!(names_facade(
        "[dependencies]\nacacia = { path = \"x\", features = [\"acacia-networking\"] }\n"
    ));
    assert!(names_facade("[target.'cfg(unix)'.dependencies.acacia]\npath = \"x\"\n"));
    assert!(!names_facade("[dependencies]\nacacia-net = { path = \"x\" }\n"));
    assert!(!names_facade("[dev-dependencies]\nacacia = { path = \"x\" }\n"));
}

#[test]
fn the_roots_name_the_facade_or_the_engine_crates() {
    assert_eq!(net_root(true).to_string(), quote!(::acacia::__private::net).to_string());
    assert_eq!(net_root(false).to_string(), quote!(::acacia_net::__private).to_string());
    assert_eq!(
        script_api_root(true).to_string(),
        quote!(::acacia::__private::script).to_string()
    );
    assert_eq!(
        script_api_root(false).to_string(),
        quote!(::acacia_script_rs::__private).to_string()
    );
    assert_eq!(
        NET.to_token_stream().to_string(),
        quote!(::acacia_net::__private).to_string()
    );
    assert_eq!(
        SCRIPT_API.to_token_stream().to_string(),
        quote!(::acacia_script_rs::__private).to_string()
    );
}
