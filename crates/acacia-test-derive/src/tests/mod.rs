use super::*;

#[test]
fn rejects_invalid_case_configuration_before_emitting_registration() {
    assert!(syn::parse_str::<parse::Options>("unknown = 1").is_err());
    assert!(syn::parse_str::<parse::Options>("max_frames = 1, max_frames = 2").is_err());
    assert!(syn::parse_str::<parse::Case>("\"bad\", value = 1, value = 2").is_err());
    let item = syn::parse_quote! {
        #[test_case("bad", missing = 2)]
        struct Case { value: u32 }
    };
    assert!(expand(syn::parse_str("").unwrap(), item).is_err());
}

#[test]
fn discovery_metadata_rejects_authored_expressions() {
    for expression in [
        "make_value()",
        "{ side_effect(); 1 }",
        "VALUE.method()",
        "|_| 1",
        "[make_value()]",
        "Some(make_value())",
        "if true { 1 } else { 2 }",
    ] {
        assert!(
            syn::parse_str::<parse::Case>(&format!("\"case\", value = {expression}")).is_err(),
            "{expression}"
        );
        assert!(
            syn::parse_str::<parse::Options>(&format!("max_frames = {expression}")).is_err(),
            "{expression}"
        );
    }
}

#[test]
fn discovery_metadata_accepts_literals_constants_and_engine_owned_containers() {
    for expression in ["-2", "LIMIT", "module::LIMIT", "[1, 2]", "Some(-1)", "None"] {
        syn::parse_str::<parse::Case>(&format!("\"case\", value = {expression}")).unwrap();
    }
    syn::parse_str::<parse::Options>(
        "fixture = FIXTURE, plan = PLAN, instance = \"client\", tags = [\"world\"], fixed_delta = Some(0.02), \
         max_frames = LIMIT",
    )
    .unwrap();
}
