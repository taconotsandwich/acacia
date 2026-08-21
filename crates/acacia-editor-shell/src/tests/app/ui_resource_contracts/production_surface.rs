#[test]
fn production_app_has_no_ambient_or_compatibility_ui_resource_surface() {
    let owners = [
        "UiResources",
        "GraphSurfaceState",
        "ThumbnailCache",
        "FloatingWindows",
        "ToastQueue",
    ];
    let modules = [
        "ui_resources",
        "graph_surface",
        "thumbnails",
        "floating_windows",
        "dock_floating",
        "toast",
    ];
    let mut definitions = std::collections::BTreeMap::<&str, usize>::new();
    for path in ui_resource_sources() {
        let source = std::fs::read_to_string(&path).expect("read app Rust source");
        let tokens = production_tokens(&source);
        for legacy in [
            "THUMBS",
            "TOASTS",
            "FLOATING_WINDOWS",
            "clear_thumbnail_cache",
            "clear_floating_windows",
            "clear_toasts",
        ] {
            assert!(
                !tokens.iter().any(|token| token == legacy),
                "{} retained ambient UI resource surface `{legacy}`",
                path.display()
            );
        }
        assert!(
            !tokens.iter().any(|token| token == "thread_local"),
            "{} retained ambient production thread-local state or an alias to it",
            path.display()
        );
        assert!(
            !use_is_compatibility(&tokens, &owners, &modules),
            "{} retained a UI owner alias, wildcard import, or re-export",
            path.display()
        );
        assert!(
            !aliases_trait(&tokens, FORBIDDEN_OWNER_TRAITS),
            "{} aliases an ownership/compatibility trait and evades canonical trait checks",
            path.display()
        );

        for owner in owners {
            *definitions.entry(owner).or_default() += count_sequence(&tokens, &["struct", owner]);
            for trait_name in FORBIDDEN_OWNER_TRAITS {
                assert!(
                    !implements_trait_for_owner(&tokens, trait_name, owner),
                    "{} retained `{trait_name}` ownership compatibility involving `{owner}`",
                    path.display()
                );
            }
            assert!(
                !declaration_mentions(&tokens, "type", owner)
                    && !declaration_mentions(&tokens, "static", owner)
                    && !declaration_mentions(&tokens, "const", owner),
                "{} retained an alias, static, or const authority for `{owner}`",
                path.display()
            );
        }
    }
    for owner in owners {
        assert_eq!(
            definitions.get(owner),
            Some(&1),
            "{owner} must have exactly one production definition"
        );
    }
}
