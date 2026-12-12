use super::*;

fn expand_tokens(input: TokenStream) -> String {
    let input: DeriveInput = syn::parse2(input).unwrap();
    expand(&input).unwrap().to_string()
}

fn expand_error(input: TokenStream) -> String {
    let input: DeriveInput = syn::parse2(input).unwrap();
    expand(&input).unwrap_err().to_string()
}

/// The `ComponentClone` constructor the expansion declares `CLONE` with.
fn declared_clone(expanded: &str) -> &str {
    let constructor = "ComponentClone :: ";
    let rest = &expanded[expanded.find(constructor).unwrap() + constructor.len()..];
    &rest[..rest.find(" (").unwrap()]
}

#[test]
fn a_plain_component_is_copied_by_default() {
    let expanded = expand_tokens(quote! { struct Health(u32); });
    assert_eq!(declared_clone(&expanded), "copy");
    assert!(expanded.contains("\"Health\""));
    assert!(!expanded.contains("MapEntities"));
    assert!(!expanded.contains("ENABLEABLE"));
}

#[test]
fn each_declared_clone_behaviour_picks_its_constructor() {
    for (spelling, constructor) in [
        ("copy", "copy"),
        ("skip", "skip"),
        ("skip_entity", "skip_entity"),
        ("never", "never"),
    ] {
        let behaviour: syn::Ident = syn::parse_str(spelling).unwrap();
        let expanded = expand_tokens(quote! {
            #[component(clone = #behaviour)]
            struct Probe;
        });
        assert_eq!(declared_clone(&expanded), constructor, "{spelling}");
    }
}

#[test]
fn clone_combines_with_the_other_declarations() {
    let expanded = expand_tokens(quote! {
        #[component(enableable, name = "Renamed")]
        #[component(clone = skip)]
        struct Probe;
    });
    assert_eq!(declared_clone(&expanded), "skip");
    assert!(expanded.contains("const ENABLEABLE : bool = true ;"));
    assert!(expanded.contains("EnableableComponent"));
    assert!(expanded.contains("\"Renamed\""));
}

#[test]
fn a_second_clone_declaration_is_an_error() {
    let error = expand_error(quote! {
        #[component(clone = skip, clone = never)]
        struct Probe;
    });
    assert_eq!(error, "duplicate `clone` declaration");
}

#[test]
fn an_unknown_clone_behaviour_is_an_error() {
    let error = expand_error(quote! {
        #[component(clone = deep)]
        struct Probe;
    });
    assert_eq!(
        error,
        "unsupported clone behaviour; expected `copy`, `skip`, `skip_entity` or `never`"
    );
}

#[test]
fn an_unknown_component_attribute_names_every_supported_one() {
    let error = expand_error(quote! {
        #[component(shared)]
        struct Probe;
    });
    assert_eq!(
        error,
        "unsupported #[component] attribute; expected `enableable`, `name` or `clone`"
    );
}

#[test]
fn an_unmarked_entity_field_of_a_copied_struct_is_an_error() {
    let error = expand_error(quote! {
        struct Follow {
            distance: f32,
            target: Option<Entity>,
        }
    });
    assert_eq!(
        error,
        "`Follow` holds an `Entity` in field `target`, so a plain copy would keep pointing at the original's \
         target. Mark the field #[entities] so a clone redirects it, or declare #[component(clone = skip)], \
         #[component(clone = skip_entity)] or #[component(clone = never)]"
    );
}

#[test]
fn an_entity_nested_in_an_array_type_is_found() {
    let error = expand_error(quote! {
        struct Slots(u8, SmallVec<[acacia_core::Entity; 4]>);
    });
    assert!(error.starts_with("`Slots` holds an `Entity` in field `1`,"), "{error}");
}

#[test]
fn an_entity_in_a_copied_enum_asks_for_a_declaration() {
    let error = expand_error(quote! {
        enum Target {
            Nothing,
            Node(Entity),
        }
    });
    assert_eq!(
        error,
        "`Target` holds an `Entity` in variant `Node`, so a plain copy would keep pointing at the original's \
         target. Declare #[component(clone = skip)], #[component(clone = skip_entity)] or \
         #[component(clone = never)]"
    );
}

#[test]
fn a_type_that_is_not_copied_may_hold_unmarked_entities() {
    for behaviour in ["skip", "skip_entity", "never"] {
        let behaviour: syn::Ident = syn::parse_str(behaviour).unwrap();
        let expanded = expand_tokens(quote! {
            #[component(clone = #behaviour)]
            struct Owner {
                tilemap: Entity,
            }
        });
        assert!(!expanded.contains("MapEntities"));
    }
}

#[test]
fn a_field_whose_name_contains_entity_is_not_an_entity() {
    let expanded = expand_tokens(quote! {
        struct Counts {
            entity_count: u32,
            kind: EntityKind,
        }
    });
    assert_eq!(declared_clone(&expanded), "copy");
}

#[test]
fn marked_fields_map_through_map_entities_and_declare_the_mapping_copy() {
    let expanded = expand_tokens(quote! {
        struct Joint {
            #[entities]
            body_a: Entity,
            #[entities]
            body_b: Option<Entity>,
            stiffness: f32,
        }
    });
    assert_eq!(declared_clone(&expanded), "copy_mapping_entities");
    assert!(expanded.contains("impl acacia_ecs :: component :: MapEntities for Joint"));
    assert!(expanded.contains("acacia_ecs :: component :: MapEntities :: map_entities (& mut self . body_a , map) ;"));
    assert!(expanded.contains("acacia_ecs :: component :: MapEntities :: map_entities (& mut self . body_b , map) ;"));
    assert!(!expanded.contains("self . stiffness"));
}

#[test]
fn a_marked_tuple_field_maps_by_index() {
    let expanded = expand_tokens(quote! {
        struct Socket(f32, #[entities] Vec<Bone>);
    });
    assert_eq!(declared_clone(&expanded), "copy_mapping_entities");
    assert!(expanded.contains("map_entities (& mut self . 1 , map) ;"));
}

#[test]
fn a_mark_on_a_component_that_is_not_copied_is_an_error() {
    let error = expand_error(quote! {
        #[component(clone = never)]
        struct Owner {
            #[entities]
            tilemap: Entity,
        }
    });
    assert_eq!(
        error,
        "#[entities] redirects the entities of a copy, and this component is not copied"
    );
}

#[test]
fn a_mark_on_an_enum_field_is_an_error() {
    let error = expand_error(quote! {
        enum Target {
            Node(#[entities] Entity),
        }
    });
    assert!(error.starts_with("#[entities] marks struct fields;"), "{error}");
}

#[test]
fn a_mark_takes_no_arguments() {
    let input: DeriveInput = syn::parse2(quote! {
        struct Probe {
            #[entities(all)]
            target: Entity,
        }
    })
    .unwrap();
    assert!(expand(&input).is_err());
}

#[test]
fn a_generic_copy_requires_clone_of_the_type() {
    let expanded = expand_tokens(quote! {
        struct Wrapper<T: Send + Sync + 'static> {
            value: T,
        }
    });
    assert!(expanded.contains("where Wrapper < T > : :: core :: clone :: Clone"));

    let expanded = expand_tokens(quote! {
        #[component(clone = never)]
        struct Wrapper<T: Send + Sync + 'static> {
            value: T,
        }
    });
    assert!(!expanded.contains(":: core :: clone :: Clone"));
}

#[test]
fn the_mapping_impl_keeps_the_type_s_own_bounds_only() {
    let expanded = expand_tokens(quote! {
        struct Wrapper<T: Send + Sync + 'static> {
            #[entities]
            target: Entity,
            value: T,
        }
    });
    assert!(
        expanded
            .contains("impl < T : Send + Sync + 'static > acacia_ecs :: component :: MapEntities for Wrapper < T > {")
    );
}
