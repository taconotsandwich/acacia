use super::source_contract::{
    aliases_trait, constructor_reference_count, has_sequence, macro_body_mentions,
    production_tokens, use_is_compatibility,
};
use super::use_contract::implements_trait_for_owner;

#[test]
fn production_scanner_handles_literals_nested_test_cfg_and_grouped_imports() {
    let source = r###"
        // UiResources::new();
        const TEXT: &str = "ThumbnailCache::new()";
        struct Example {
            #[cfg(all(test, not(feature = "slow")))]
            test_field: UiResources,
            live_field: usize,
        }
        enum Choice {
            #[cfg(any(test, all(test, feature = "slow")))]
            TestOnly,
            Live,
        }
        #[cfg(any(test, feature = "live"))]
        fn conditionally_live() { UiResources::new(); }
        #[cfg(all(feature = "x", not(feature = "x")))]
        fn impossible_single_cfg() { UiResources::new(); }
        #[cfg(all(feature = "x", not(feature = "y")))]
        fn distinct_feature_values_can_be_live() {}
        #[cfg(all(target_os = "linux", not(target_os = "windows")))]
        fn distinct_target_values_can_be_live() {}
        #[cfg(feature = "x")]
        #[cfg(not(feature = "x"))]
        fn impossible_split_cfg() { UiResources::new(); }
        #[cfg_attr(test, cfg(test))]
        fn cfg_attr_is_live_in_production() { UiResources::new(); }
        #[cfg_attr(not(test), cfg(test))]
        fn cfg_attr_is_test_only_in_production() { UiResources::new(); }
        mod inner_test_only {
            #![cfg(test)]
            static CACHE: UiResources = UiResources::new();
        }
        use crate::{thumbnails::ThumbnailCache, other::Thing as Renamed};
    "###;
    let tokens = production_tokens(source);
    assert!(!has_sequence(&tokens, &["test_field", ":", "UiResources"]));
    assert!(!tokens.iter().any(|token| token == "TestOnly"));
    assert!(tokens.iter().any(|token| token == "live_field"));
    assert!(tokens.iter().any(|token| token == "Live"));
    assert!(tokens.iter().any(|token| token == "conditionally_live"));
    assert!(!tokens.iter().any(|token| token == "impossible_single_cfg"));
    assert!(tokens
        .iter()
        .any(|token| token == "distinct_feature_values_can_be_live"));
    assert!(tokens
        .iter()
        .any(|token| token == "distinct_target_values_can_be_live"));
    assert!(!tokens.iter().any(|token| token == "impossible_split_cfg"));
    assert!(tokens
        .iter()
        .any(|token| token == "cfg_attr_is_live_in_production"));
    assert!(!tokens
        .iter()
        .any(|token| token == "cfg_attr_is_test_only_in_production"));
    assert!(!tokens.iter().any(|token| token == "CACHE"));
    assert!(
        !production_tokens("#[cfg(test)] impl Trait<{ let n = 1; n }> for Owner {}")
            .iter()
            .any(|token| token == "Owner")
    );
    assert_eq!(
        constructor_reference_count(
            &production_tokens("fn live() { #[cfg(test)] let _ = 1 < 2; UiResources::new(); }"),
            "UiResources",
            "new",
        ),
        1
    );
    assert!(
        !production_tokens("#[cfg(test)] impl Trait<fn() -> u8, Owner> for Hidden {}")
            .iter()
            .any(|token| token == "Owner")
    );
    assert!(
        !production_tokens(
            "mod hidden { #![cfg_attr(not(test), cfg(test))] static CACHE: UiResources = UiResources::new(); }"
        )
        .iter()
        .any(|token| token == "CACHE")
    );
    assert!(
        !production_tokens(
            "mod hidden { #![cfg(feature = \"x\")] #![cfg(not(feature = \"x\"))] static CACHE: UiResources = UiResources::new(); }"
        )
        .iter()
        .any(|token| token == "CACHE")
    );
    assert_eq!(
        constructor_reference_count(
            &production_tokens("fn live() { stringify!(#![cfg(test)]); UiResources::new(); }"),
            "UiResources",
            "new"
        ),
        1
    );
    let inactive_derive = production_tokens(
        "#[cfg_attr(test, derive(Default))] struct ProductionOwner { value: usize }",
    );
    assert!(!inactive_derive.iter().any(|token| token == "Default"));
    assert!(!use_is_compatibility(
        &tokens,
        &["ThumbnailCache"],
        &["thumbnails"]
    ));
    assert!(use_is_compatibility(
        &production_tokens("use crate::thumbnails::{is_image_path, *};"),
        &["ThumbnailCache"],
        &["thumbnails"]
    ));
    assert!(use_is_compatibility(
        &production_tokens("pub use crate::ui_resources::UiResources;"),
        &["UiResources"],
        &["ui_resources"]
    ));
    assert!(aliases_trait(
        &production_tokens("use std::clone::Clone as OwnerCopy;"),
        &["Clone"]
    ));
    assert!(!implements_trait_for_owner(
        &production_tokens("impl<T: Clone> OtherTrait<T> for Owner {}"),
        "Clone",
        "Owner"
    ));
    assert!(implements_trait_for_owner(
        &production_tokens("impl AsRef<Child> for Owner {}"),
        "AsRef",
        "Owner"
    ));
    assert!(implements_trait_for_owner(
        &production_tokens("impl From<Owner> for Wrapper {}"),
        "From",
        "Owner"
    ));
    assert!(implements_trait_for_owner(
        &production_tokens("impl From<[u8; { 1 }]> for Owner {}"),
        "From",
        "Owner"
    ));
    assert_eq!(
        constructor_reference_count(
            &production_tokens(
                "Owner::new; (Owner::new)(); <crate::Owner>::new(); \
                 <Owner as Factory>::new(); <(Owner)>::new(); \
                 Vec::<Owner>::new(); <Vec<Owner>>::new();"
            ),
            "Owner",
            "new"
        ),
        5
    );
    assert_eq!(
        constructor_reference_count(&production_tokens("Owner::r#new();"), "Owner", "new"),
        1
    );
    assert!(!macro_body_mentions(
        &production_tokens(
            "use crate::ThumbnailCache; thread_local! { static OTHER: Cell<u8> = Cell::new(0); }"
        ),
        "thread_local",
        &["ThumbnailCache"]
    ));
    assert!(macro_body_mentions(
        &production_tokens(
            "thread_local! { static CACHE: ThumbnailCache = ThumbnailCache::new(); }"
        ),
        "thread_local",
        &["ThumbnailCache"]
    ));
}
