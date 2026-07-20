use super::owner_contract::{
    audit_owner_impls, constructor_contexts, direct_owner_literal_count, private_named_fields,
    OwnerImplAudit,
};
use super::production_modules::normalized_relative;
use super::source_contract::{
    aliases_trait, constructor_reference_count, count_sequence, declaration_mentions, has_sequence,
    production_tokens, rust_lexemes, rust_sources, use_is_compatibility,
};
use super::use_contract::{implements_trait_for_owner, production_imports_glob};

const FORBIDDEN_OWNER_TRAITS: &[&str] = &[
    "Clone",
    "Copy",
    "Default",
    "Deref",
    "DerefMut",
    "AsRef",
    "AsMut",
    "Borrow",
    "BorrowMut",
    "From",
    "Into",
    "TryFrom",
    "TryInto",
    "ToOwned",
];

fn source_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn ui_resource_sources() -> Vec<std::path::PathBuf> {
    rust_sources(&source_root())
}

fn retained_fields<'a>(source: &'a str, declaration: &str) -> &'a str {
    let start = source
        .find(declaration)
        .unwrap_or_else(|| panic!("missing `{declaration}`"));
    let body = &source[start + declaration.len()..];
    let end = body
        .find("\n}")
        .unwrap_or_else(|| panic!("unterminated `{declaration}`"));
    &body[..end]
}

fn assert_ordered(tokens: &[String], steps: &[&str], contract: &str) {
    let mut cursor = 0;
    for step in steps {
        let expected = rust_lexemes(step);
        cursor = tokens[cursor..]
            .windows(expected.len())
            .position(|window| window == expected)
            .map(|index| cursor + index + expected.len())
            .unwrap_or_else(|| panic!("{contract} must contain `{step}` in order"));
    }
}

fn braced_item<'a>(tokens: &'a [String], signature: &str) -> &'a [String] {
    let signature_text = signature;
    let signature_tokens = rust_lexemes(signature_text);
    let signature = tokens
        .windows(signature_tokens.len())
        .position(|window| window == signature_tokens)
        .unwrap_or_else(|| panic!("missing `{signature_text}`"));
    let open = tokens[signature..]
        .iter()
        .position(|token| token == "{")
        .map(|index| signature + index)
        .expect("item body");
    let mut depth = 0usize;
    for index in open..tokens.len() {
        match tokens[index].as_str() {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return &tokens[open + 1..index];
                }
            }
            _ => {}
        }
    }
    panic!("unterminated `{signature_text}`")
}

fn count_snippet(tokens: &[String], snippet: &str) -> usize {
    let expected = rust_lexemes(snippet);
    count_sequence(
        tokens,
        &expected.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

fn assert_explicit_owner(source: &str, owner: &str) {
    let tokens = production_tokens(source);
    let struct_name = tokens
        .windows(2)
        .position(|window| window[0] == "struct" && window[1] == owner)
        .unwrap_or_else(|| panic!("missing `{owner}` owner declaration"));
    let item_start = tokens[..struct_name]
        .iter()
        .rposition(|token| matches!(token.as_str(), ";" | "}"))
        .map_or(0, |index| index + 1);
    for trait_name in FORBIDDEN_OWNER_TRAITS {
        let derives_trait = tokens[item_start..struct_name]
            .iter()
            .any(|token| token == "derive")
            && tokens[item_start..struct_name]
                .iter()
                .any(|token| token == trait_name);
        assert!(
            !derives_trait && !implements_trait_for_owner(&tokens, trait_name, owner),
            "{owner} must not expose `{trait_name}` ownership compatibility"
        );
    }
}

fn assert_absent_tokens(module: &str, source: &str, forbidden: &[&str]) {
    let tokens = production_tokens(source);
    for token in forbidden {
        assert!(
            !tokens.iter().any(|candidate| candidate == token),
            "{module} must not depend on `{token}`"
        );
    }
}

fn sequence_sites(
    sources: &[(std::path::PathBuf, Vec<String>)],
    root: &std::path::Path,
    sequence: &[&str],
) -> Vec<String> {
    let mut sites = Vec::new();
    for (path, tokens) in sources {
        let relative = normalized_relative(path, root);
        sites.extend(std::iter::repeat_n(
            relative,
            count_sequence(tokens, sequence),
        ));
    }
    sites
}

fn constructor_sites(
    sources: &[(std::path::PathBuf, Vec<String>)],
    root: &std::path::Path,
    owner: &str,
    constructor: &str,
) -> Vec<String> {
    let mut sites = Vec::new();
    for (path, tokens) in sources {
        sites.extend(std::iter::repeat_n(
            normalized_relative(path, root),
            constructor_reference_count(tokens, owner, constructor),
        ));
    }
    sites
}

fn constructor_context_sites(
    sources: &[(std::path::PathBuf, Vec<String>)],
    root: &std::path::Path,
    owner: &str,
    constructor: &str,
) -> Vec<String> {
    let mut sites = Vec::new();
    for (path, _) in sources {
        let source = std::fs::read_to_string(path).expect("read constructor source");
        let relative = normalized_relative(path, root);
        sites.extend(
            constructor_contexts(&source, owner, constructor)
                .into_iter()
                .map(|context| format!("{relative}::{context}")),
        );
    }
    sites.sort();
    sites
}

fn expected_owner_methods(owner: &str) -> &'static [&'static str] {
    match owner {
        "UiResources" => &[
            "floating_windows",
            "graph_surface",
            "new",
            "thumbnails",
            "toasts",
        ],
        "GraphSurfaceState" => &[
            "clear_document",
            "clear_projection",
            "compensate_origin",
            "drag_snap",
            "elements_in_rect",
            "hit_at",
            "new",
            "ranked_create_options",
            "replace_create_source",
            "set_projection",
        ],
        "ThumbnailCache" => &[
            "clear_all",
            "clear_renders",
            "has_render",
            "image_preview_for",
            "insert_render",
            "new",
            "placeholder_for_kind",
            "retain_renders",
            "thumbnail_for",
        ],
        "FloatingWindows" => &[
            "contains",
            "find_map",
            "for_each",
            "hide_all_windows",
            "new",
            "release_all_windows",
            "remove_panel",
            "restore_panel",
            "restore_panels",
            "retain_window",
            "show_panel",
            "show_panel_inner",
            "weak_snapshot",
        ],
        "ToastQueue" => &["clear", "new", "push", "wire_actions"],
        _ => panic!("unknown UI owner `{owner}`"),
    }
}

#[test]
fn editor_application_releases_ui_resources_before_window_and_gpu() {
    let source = include_str!("../application.rs");
    let tokens = production_tokens(source);
    let shutdown = braced_item(&tokens, "fn shutdown(&mut self)");
    assert_ordered(
        shutdown,
        &[
            "drop(self.live_endpoint.take())",
            "drop(self.viewport_timer.take())",
            "actions.background().shutdown()",
            "actions.ui().floating_windows().release_all_windows()",
            "actions.render().shutdown()",
            "actions.ui().thumbnails().clear_all()",
            "actions.ui().toasts().clear()",
            "drop(viewport_input)",
            "drop(actions)",
            "drop(self.window.take())",
            "drop(self.gpu_context.take())",
        ],
        "lifecycle cleanup",
    );

    for cleanup in [
        "drop(self.live_endpoint.take())",
        "drop(self.viewport_timer.take())",
        "actions.background().shutdown()",
        "actions.ui().floating_windows().release_all_windows()",
        "actions.render().shutdown()",
        "actions.ui().thumbnails().clear_all()",
        "actions.ui().toasts().clear()",
        "drop(actions)",
    ] {
        assert_eq!(
            count_snippet(shutdown, cleanup),
            1,
            "cleanup `{cleanup}` must have one owner"
        );
    }

    for cleanup in [
        ".floating_windows().release_all_windows()",
        ".thumbnails().clear_all()",
        ".toasts().clear()",
    ] {
        assert_eq!(
            count_snippet(shutdown, cleanup),
            2,
            "interactive and smoke states must each release owned UI resource `{cleanup}`"
        );
    }
    assert_ordered(
        shutdown,
        &[
            "ApplicationState::Smoke {",
            "ui.floating_windows().release_all_windows()",
            "ui.thumbnails().clear_all()",
            "ui.toasts().clear()",
            "drop((session, managed_editor, snapshot, project_root, ui))",
            "drop(self.window.take())",
            "drop(self.gpu_context.take())",
        ],
        "smoke lifecycle cleanup",
    );

    let shell_tokens = production_tokens(include_str!("../shell_actions.rs"));
    let prepare_quit = braced_item(&shell_tokens, "fn prepare_quit(");
    assert_eq!(
        prepare_quit,
        rust_lexemes("let response = confirm_quit(context, window); if response == CloseRequestResponse::HideWindow { context.ui().floating_windows().hide_all_windows(); } response"),
        "guarded quit visibility cleanup",
    );
    assert_eq!(
        count_sequence(&shell_tokens, &["prepare_quit"]),
        3,
        "OS close and File > Exit must share one floating-window cleanup boundary"
    );
}

#[test]
fn ui_lifetime_resources_are_owned_by_the_application_graph() {
    let app_root = include_str!("../../app.rs");
    let application = include_str!("../application.rs");
    let context = include_str!("../action_context.rs");
    let resources = include_str!("../ui_resources.rs");
    let graph_surface_state = include_str!("../graph_surface/state.rs");
    let floating_construction = include_str!("../dock_floating.rs");
    let floating = include_str!("../floating_windows.rs");
    let console = include_str!("../console.rs");
    let surface_projection = include_str!("../surface_projection.rs");
    let surface_sync = include_str!("../surface_sync.rs");
    let viewport_reflect = include_str!("../viewport_reflect.rs");
    let viewport_startup = include_str!("../viewport_startup.rs");
    let import_events = include_str!("../background_work/import_watcher/events.rs");
    let toasts = include_str!("../toast.rs");
    let thumbnails = include_str!("../../thumbnails.rs");

    assert!(
        app_root.contains("mod ui_resources;")
            && app_root.contains("mod floating_windows;")
            && app_root.contains("mod dock_floating;")
            && app_root.contains("mod surface_projection;")
    );
    assert!(!app_root.contains("mod shared_state;"));
    let mut ui_fields = private_named_fields(resources, "UiResources");
    ui_fields.sort();
    assert_eq!(
        ui_fields,
        [
            (
                "floating_windows".to_string(),
                "FloatingWindows".to_string(),
            ),
            ("graph_surface".to_string(), "GraphSurfaceState".to_string()),
            ("thumbnails".to_string(), "ThumbnailCache".to_string()),
            ("toasts".to_string(), "ToastQueue".to_string()),
        ],
        "UiResources must be the exact four-owner UI lifetime aggregate"
    );

    let action_state = retained_fields(context, "pub(super) struct ActionState {");
    assert!(action_state.contains("pub(super) ui: UiResources,"));
    let smoke_state = retained_fields(application, "enum ApplicationState {");
    assert!(smoke_state.contains("Smoke {") && smoke_state.contains("ui: Box<UiResources>,"));
    assert!(application.contains("let ui = UiResources::new();"));
    assert!(application.contains("ActionContext::compose(ActionState {"));
    assert!(application.contains("managed_editor,\n            ui,"));

    for (leaf, source) in [
        ("dock_floating", floating_construction),
        ("floating_windows", floating),
        ("console", console),
        ("surface_projection", surface_projection),
        ("surface_sync", surface_sync),
        ("viewport_reflect", viewport_reflect),
        ("viewport_startup", viewport_startup),
        ("builds", include_str!("../background_work/builds.rs")),
        (
            "import_watcher",
            include_str!("../background_work/import_watcher.rs"),
        ),
        ("import_events", import_events),
        (
            "model_thumbnails",
            include_str!("../background_work/model_thumbnails.rs"),
        ),
        ("script_build", include_str!("../script_build.rs")),
        ("smoke_checks", include_str!("../smoke_checks.rs")),
        ("smoke_mode", include_str!("../smoke_mode.rs")),
    ] {
        let tokens = production_tokens(source);
        assert!(
            !tokens.iter().any(|token| token == "UiResources"),
            "{leaf} must depend on the narrow UI resource it consumes"
        );
    }
    assert_absent_tokens(
        "floating_windows",
        floating,
        &[
            "app",
            "ActionContext",
            "UiResources",
            "console",
            "surface_sync",
            "dock_actions",
        ],
    );
    let floating_tokens = production_tokens(floating);
    for (index, token) in floating_tokens.iter().enumerate() {
        if token == "super" {
            assert!(
                index >= 2
                    && floating_tokens[index - 2] == "pub"
                    && floating_tokens[index - 1] == "("
                    && floating_tokens
                        .get(index + 1)
                        .is_some_and(|token| token == ")"),
                "floating_windows may use `super` only as a visibility restriction"
            );
        }
    }
    assert_eq!(
        count_sequence(&floating_tokens, &["crate"]),
        1,
        "floating_windows must import only its generated window type from the crate"
    );
    assert!(has_sequence(
        &floating_tokens,
        &["use", "crate", ":", ":", "FloatingPanelWindow", ";"]
    ));
    assert!(
        !production_imports_glob(import_events),
        "import-watcher events must not inherit parent authority through a glob"
    );
    assert_absent_tokens(
        "dock_floating",
        floating_construction,
        &["UiResources", "console", "surface_sync", "dock_actions"],
    );
    assert_absent_tokens(
        "surface_sync",
        surface_sync,
        &["UiResources", "dock_floating"],
    );
    assert_absent_tokens(
        "surface_projection",
        surface_projection,
        &[
            "UiResources",
            "FloatingWindows",
            "dock_floating",
            "surface_sync",
        ],
    );

    for (name, source) in [
        ("UiResources", resources),
        ("GraphSurfaceState", graph_surface_state),
        ("FloatingWindows", floating),
        ("ToastQueue", toasts),
        ("ThumbnailCache", thumbnails),
    ] {
        assert_explicit_owner(source, name);
        let _ = private_named_fields(source, name);
    }

    let root = source_root().canonicalize().expect("canonical source root");
    let sources = rust_sources(&root)
        .iter()
        .map(|path| {
            let source = std::fs::read_to_string(path).expect("read Rust source");
            (path.clone(), production_tokens(&source))
        })
        .collect::<Vec<_>>();
    let ui_resource_files = sources
        .iter()
        .filter(|(_, tokens)| tokens.iter().any(|token| token == "UiResources"))
        .map(|(path, _)| normalized_relative(path, &root))
        .collect::<Vec<_>>();
    assert_eq!(
        ui_resource_files,
        [
            "app/action_context.rs",
            "app/application.rs",
            "app/background_work.rs",
            "app/ui_resources.rs",
        ],
        "only the composition root and its explicit context bridges may depend on UiResources"
    );

    for (owner, constructor, expected_file, expected_context) in [
        (
            "UiResources",
            "new",
            "app/application.rs",
            "app/application.rs::EditorApplication::new",
        ),
        (
            "GraphSurfaceState",
            "new",
            "app/ui_resources.rs",
            "app/ui_resources.rs::UiResources::new",
        ),
        (
            "ThumbnailCache",
            "new",
            "app/ui_resources.rs",
            "app/ui_resources.rs::UiResources::new",
        ),
        (
            "FloatingWindows",
            "new",
            "app/ui_resources.rs",
            "app/ui_resources.rs::UiResources::new",
        ),
        (
            "ToastQueue",
            "new",
            "app/ui_resources.rs",
            "app/ui_resources.rs::UiResources::new",
        ),
    ] {
        assert_eq!(
            constructor_sites(&sources, &root, owner, constructor),
            vec![expected_file.to_string()],
            "{owner} must have one production construction site"
        );
        assert_eq!(
            constructor_context_sites(&sources, &root, owner, constructor),
            [expected_context],
            "{owner} must be constructed directly by its composition owner"
        );
        let mut audit = OwnerImplAudit::default();
        let mut direct_owner_literals = 0;
        for (path, _) in &sources {
            let source = std::fs::read_to_string(path).expect("read owner source");
            audit.merge(audit_owner_impls(&source, owner, constructor));
            direct_owner_literals += direct_owner_literal_count(&source, owner);
        }
        audit.inherent_methods.sort();
        assert_eq!(
            audit.inherent_methods,
            expected_owner_methods(owner),
            "{owner} must expose one intentional inherent method surface"
        );
        assert_eq!(
            audit.inherent_impl_count,
            if owner == "FloatingWindows" { 2 } else { 1 },
            "{owner} must retain its intentional inherent implementation count"
        );
        assert_eq!(
            audit.trait_impl_count, 0,
            "{owner} must not gain trait compatibility"
        );
        assert_eq!(
            audit.direct_literals, 1,
            "{owner} must have one direct literal"
        );
        assert_eq!(
            audit.constructor_delegations, 0,
            "{owner} must not wrap its constructor"
        );
        assert_eq!(
            direct_owner_literals, 0,
            "{owner} literals must use the constructor boundary"
        );
    }
    assert_eq!(
        constructor_sites(&sources, &root, "FloatingPanelWindow", "new"),
        ["app/dock_floating.rs"],
        "dock_floating must be the sole floating-component constructor"
    );
    assert_eq!(
        sequence_sites(&sources, &root, &["retain_window"]),
        ["app/dock_floating.rs", "app/floating_windows.rs"],
        "dock_floating must be the sole registry insertion authority"
    );
    assert_eq!(
        sequence_sites(&sources, &root, &["release_all_windows"]),
        [
            "app/application.rs",
            "app/application.rs",
            "app/floating_windows.rs",
        ],
        "only the two application shutdown arms may drain floating windows"
    );
}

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
