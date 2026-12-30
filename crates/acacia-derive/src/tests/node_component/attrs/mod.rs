use proc_macro2::TokenStream;
use quote::{ToTokens, quote};
use syn::{DeriveInput, parse_quote};

use super::{parse_container, parse_fields};

fn container(options: TokenStream) -> DeriveInput {
    parse_quote!(
        #[node_component(#options)]
        struct Probe {}
    )
}

fn field(options: TokenStream) -> DeriveInput {
    parse_quote!(
        struct Probe {
            #[node_component(#options)]
            value: u32,
        }
    )
}

fn tokens(value: impl ToTokens) -> String {
    value.into_token_stream().to_string()
}

#[test]
fn container_defaults_and_dimensioned_names_are_preserved() {
    let attrs = parse_container(&container(quote!(key = "probe", category = Core))).unwrap();
    assert_eq!(attrs.name, "Probe");
    assert_eq!(attrs.display_name, "Probe");
    assert_eq!(attrs.classification, "authoring");
    assert_eq!(attrs.dimension, "Any");
    assert_eq!(attrs.role, "Any");

    let attrs = parse_container(&container(quote!(
        key = "probe",
        category = Core,
        name = "PointLight3D"
    )))
    .unwrap();
    assert_eq!(attrs.display_name, "PointLight3D");
}

#[test]
fn container_scalars_take_the_last_value_across_blocks() {
    let input = parse_quote! {
        #[allow(dead_code)]
        #[node_component(key = "old", name = "Old", display = "Old display",
            category = Core, classification = unknown, dimension = Unknown, role = Unknown)]
        #[node_component(key = "middle", key = "final", name = "NewName",
            display = "New display", category = Custom("terrain".to_string()),
            classification = hidden_serializable, dimension = Requires3D, role = Server)]
        struct Probe {}
    };
    let attrs = parse_container(&input).unwrap();
    assert_eq!(attrs.key.value(), "final");
    assert_eq!(attrs.name, "NewName");
    assert_eq!(attrs.display_name, "New display");
    assert_eq!(tokens(attrs.category), tokens(quote!(Custom("terrain".to_string()))));
    assert_eq!(attrs.classification, "hidden_serializable");
    assert_eq!(attrs.dimension, "Requires3D");
    assert_eq!(attrs.role, "Server");
}

#[test]
fn expressions_keep_string_literals_and_arbitrary_expression_syntax() {
    for expr in [
        quote!("not Rust syntax!"),
        quote!(r#"Custom("literal")"#),
        quote!(r#type),
        quote!(Custom(String::from("terrain"))),
        quote!({
            let value = 3;
            value + 1
        }),
        quote!(|left, right| left + right),
        quote!(factory::<u32, u64>()),
        quote!(if true { 1 } else { 2 }),
        quote!([1, 2, 3]),
        quote!(
            #[allow(unused)]
            0
        ),
    ] {
        let attrs = parse_container(&container(quote!(key = "probe", category = #expr))).unwrap();
        assert_eq!(tokens(attrs.category), tokens(expr.clone()));
        let attrs = parse_fields(&field(quote!(default = #expr))).unwrap();
        assert_eq!(tokens(attrs[0].default.as_ref().unwrap()), tokens(expr));
    }
}

#[test]
fn attributed_expressions_can_be_overridden() {
    let attrs = parse_container(&container(quote!(
        key = "probe",
        category = #[allow(unused)]
        Core,
        category = Rendering
    )))
    .unwrap();
    assert_eq!(tokens(attrs.category), tokens(quote!(Rendering)));
    let attrs = parse_fields(&field(quote!(
        default = #[allow(unused)]
        0,
        default = 1
    )))
    .unwrap();
    assert_eq!(tokens(attrs[0].default.as_ref().unwrap()), tokens(quote!(1)));
}

#[test]
fn field_scalars_override_and_markers_accumulate_in_source_order() {
    let input = parse_quote! {
        struct Probe {
            #[node_component(rename = "Old", display = "Old display", default = 1,
                attribute = "First", attribute = "Second", tooltip = "Old tip")]
            #[node_component(rename = "Middle", rename = "Final", display = "Final display",
                default = { 2 + 3 }, attribute = "First", tooltip = "Final tip")]
            value: u32,
        }
    };
    let attrs = parse_fields(&input).unwrap();
    let attrs = &attrs[0];
    assert_eq!(attrs.wire_name, "Final");
    assert_eq!(attrs.display_name, "Final display");
    assert_eq!(tokens(attrs.default.as_ref().unwrap()), tokens(quote!({ 2 + 3 })));
    assert_eq!(
        attrs.attributes.iter().map(syn::LitStr::value).collect::<Vec<_>>(),
        ["First", "Second", "First"]
    );
    assert_eq!(
        attrs.tooltip.as_ref().map(syn::LitStr::value).as_deref(),
        Some("Final tip")
    );
}

#[test]
fn raw_field_names_and_bare_group_paths_are_preserved() {
    let input = parse_quote!(
        struct Probe {
            r#type: u32,
            sort_layer: u8,
        }
    );
    let attrs = parse_fields(&input).unwrap();
    assert_eq!(attrs[0].ident.to_string(), "r#type");
    assert_eq!(attrs[0].wire_name, "r#type");
    assert_eq!(attrs[1].display_name, "Sort Layer");

    for path in [
        quote!(r#type),
        quote!(crate::adapters::r#type),
        quote!(::adapters::Keys),
        quote!(Keys<u32, u64>),
        quote!(Keys::<u32, u64>),
        quote!(Keys<'static, fn(u32, u64) -> u8>),
    ] {
        let attrs = parse_fields(&field(quote!(group = Old, group = #path))).unwrap();
        assert_eq!(tokens(attrs[0].group.as_ref().unwrap()), tokens(path));
    }
}

#[test]
fn skip_is_a_repeatable_bare_flag_and_can_have_a_default() {
    let input = parse_quote! {
        struct Probe {
            #[node_component(skip, skip)]
            #[node_component(skip, default = "literal")]
            value: &'static str,
        }
    };
    let attrs = parse_fields(&input).unwrap();
    assert!(attrs[0].skip);
    assert_eq!(tokens(attrs[0].default.as_ref().unwrap()), tokens(quote!("literal")));
    for options in [
        quote!(skip = true),
        quote!(skip = false),
        quote!(skip()),
        quote!(skip(true)),
    ] {
        assert!(parse_fields(&field(options)).is_err());
    }
}

#[test]
fn malformed_earlier_scalar_values_are_not_hidden_by_overrides() {
    for options in [
        quote!(key = 1, key = "valid", category = Core),
        quote!(key = "valid", name = 1, name = "Valid", category = Core),
        quote!(key = "valid", display = false, display = "Valid", category = Core),
        quote!(key = "valid", category = @, category = Core),
        quote!(
            key = "valid",
            category = Core,
            classification = "authoring",
            classification = authoring
        ),
        quote!(key = "valid", category = Core, dimension = module::Any, dimension = Any),
        quote!(key = "valid", category = Core, role = module::Any, role = Any),
    ] {
        assert!(parse_container(&container(options)).is_err());
    }
    for options in [
        quote!(rename = 1, rename = "Valid"),
        quote!(display = false, display = "Valid"),
        quote!(default = @, default = 1),
        quote!(group = "Keys", group = Keys),
        quote!(attribute = 1, attribute = "Valid"),
    ] {
        assert!(parse_fields(&field(options)).is_err());
    }
}

#[test]
fn option_value_syntax_is_strict() {
    for options in [
        quote!(key = ("probe"), category = Core),
        quote!(key = "probe", category = Core, name("Probe")),
        quote!(key = "probe", category = Core, classification = (authoring)),
        quote!(key = "probe", category = Core, classification = r#authoring),
        quote!(key = "probe", category = Core, dimension = "Any"),
        quote!(key = "probe", category = Core, role = "Any"),
        quote!(key = "probe", category = Core, unknown = "value"),
        quote!(r#key = "probe", category = Core),
    ] {
        assert!(parse_container(&container(options)).is_err());
    }
    for options in [
        quote!(rename = ("Field")),
        quote!(display("Field")),
        quote!(attribute = true),
        quote!(group = (Keys)),
        quote!(group = Keys()),
        quote!(group = <T as Trait>::Keys),
        quote!(group = "Keys"),
        quote!(unknown),
        quote!(r#skip),
    ] {
        assert!(parse_fields(&field(options)).is_err());
    }
}

#[test]
fn a_role_is_one_of_the_role_scopes() {
    for role in ["Any", "Client", "Server"] {
        let ident = syn::Ident::new(role, proc_macro2::Span::call_site());
        let attrs = parse_container(&container(quote!(key = "probe", category = Core, role = #ident))).unwrap();
        assert_eq!(attrs.role, role);
    }
    let error = parse_container(&container(quote!(key = "probe", category = Core, role = Host)))
        .err()
        .unwrap();
    assert_eq!(
        error.to_string(),
        "unsupported role 'Host'; expected Any, Client or Server"
    );
}

#[test]
fn required_options_keep_the_domain_explanation() {
    let error = parse_container(&container(quote!(category = Core))).err().unwrap();
    assert!(error.to_string().contains("stable UUIDv5 seed"));
    let error = parse_container(&container(quote!(key = "probe"))).err().unwrap();
    assert!(error.to_string().contains("a ComponentCategory variant"));
}

#[test]
fn group_and_skip_restrictions_keep_the_domain_explanation() {
    for (options, expected) in [
        (quote!(skip, attribute = "Marker"), "cannot carry attributes"),
        (quote!(skip, tooltip = "Tip"), "cannot carry attributes"),
        (quote!(skip, group = Keys), "no group to describe it"),
        (
            quote!(group = Keys, attribute = "Marker"),
            "cannot spell attributes of its own",
        ),
        (
            quote!(group = Keys, tooltip = "Tip"),
            "cannot spell attributes of its own",
        ),
        (quote!(group = Keys, default = 1), "field cannot spell one of its own"),
    ] {
        let error = parse_fields(&field(options)).err().unwrap();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn only_named_struct_fields_can_be_described() {
    for input in [
        parse_quote!(
            enum Probe {
                Variant,
            }
        ),
        parse_quote!(union Probe { value: u32 }),
        parse_quote!(
            struct Probe(u32);
        ),
        parse_quote!(
            struct Probe;
        ),
    ] {
        assert!(parse_fields(&input).is_err());
    }
    assert!(
        parse_fields(&parse_quote!(
            struct Probe {}
        ))
        .unwrap()
        .is_empty()
    );
}
