use crate::source::load_ui_source;
use crate::{UICompileErrorKind, assemble_authoring_manifest, compile_ui_document, compile_ui_source};
use std::path::Path;

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let page;
    let text = if name == "main.html" {
        page = format!("<!DOCTYPE html>{text}");
        page.as_str()
    } else {
        text
    };
    std::fs::write(path, text).unwrap();
}

fn compile(root: &Path) -> Result<acacia_ui_core::CompiledUIDocument, crate::UICompileErrors> {
    let entry = root.join("main.html");
    let source = load_ui_source(&entry)?;
    compile_ui_source(
        &entry.to_string_lossy(),
        &source,
        &assemble_authoring_manifest(&[]).unwrap(),
    )
}

/// Every stylesheet link: its `href` and how many inline rules, `@keyframes`
/// and `@font-face` rules precede it.
fn links(document: &acacia_ui_core::CompiledUIDocument) -> Vec<(&str, u32, u32, u32)> {
    document
        .stylesheet_links()
        .iter()
        .map(|link| (document.string(link.href), link.rules, link.keyframes, link.font_faces))
        .collect()
}

#[test]
fn shared_imports_expand_once_and_keep_definition_and_slot_origins() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        concat!(
            "<link rel=acacia-component href=controls/card.html>\n",
            "<link rel=acacia-component href=controls/badge.html>\n",
            "<x-card>\n<strong>caller</strong>\n</x-card>"
        ),
    );
    write(
        root,
        "controls/card.html",
        concat!(
            "<link rel=acacia-component href=badge.html>\n",
            "<acacia-component name=x-card>\n",
            "<div><x-badge></x-badge><slot></slot></div>\n",
            "</acacia-component>"
        ),
    );
    write(
        root,
        "controls/badge.html",
        "<acacia-component name=x-badge>\n<span>ready</span>\n</acacia-component>",
    );
    let source = load_ui_source(&root.join("main.html")).unwrap();
    assert_eq!(source.documents().len(), 3);
    let document = compile(root).unwrap();
    assert_eq!(document.instances().len(), 2);
    let nested = document.instances()[1].source;
    assert!(document.string(nested.document).ends_with("controls/card.html"));
    assert_eq!(nested.line, 3);
    for (tag, file, line) in [("span", "controls/badge.html", 2), ("strong", "main.html", 4)] {
        let node = document
            .nodes()
            .iter()
            .enumerate()
            .find_map(|(index, node)| match &node.kind {
                acacia_ui_core::compiled::CompiledNodeKind::Element(element) if document.string(element.tag) == tag => {
                    Some(acacia_ui_core::compiled::CompiledNodeId::new(index as u32))
                }
                _ => None,
            })
            .unwrap();
        let location = document.source().location(node).unwrap();
        assert_eq!(
            Path::new(document.string(location.document)),
            root.join(file).canonicalize().unwrap()
        );
        assert_eq!(location.line, line);
    }
    assert_eq!(
        acacia_ui_core::CompiledUIDocument::from_bytes(&document.to_bytes()).unwrap(),
        document
    );
}

#[test]
fn dependency_styles_precede_entry_styles_and_stylesheet_links_use_their_own_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        "<link rel=acacia-component href=controls/card.html><style>.card { width: 20px; }</style><x-card></x-card>",
    );
    write(
        root,
        "controls/card.html",
        concat!(
            "<link rel=stylesheet href=card.css>\n",
            "<style>.card { width: 10px; background-image: url(project://assets/art/panel.png); }</style>\n",
            "<acacia-component name=x-card><img src=project://assets/art/icon.png class=card></acacia-component>"
        ),
    );
    let document = compile(root).unwrap();
    assert_eq!(links(&document), [("controls/card.css", 0, 0, 0)]);
    assert_eq!(document.rules().len(), 2);
    assert_eq!(document.rules()[0].declarations[0].value.css(), "10px");
    assert_eq!(document.rules()[1].declarations[0].value.css(), "20px");
    assert!(
        document.rules()[0].declarations[1]
            .value
            .css()
            .contains("art/panel.png")
    );
    let image = document
        .nodes()
        .iter()
        .find_map(|node| match &node.kind {
            acacia_ui_core::compiled::CompiledNodeKind::Element(element) if document.string(element.tag) == "img" => {
                Some(element)
            }
            _ => None,
        })
        .unwrap();
    let src = image
        .attributes
        .iter()
        .find(|attribute| document.string(attribute.name) == "src")
        .unwrap();
    assert_eq!(document.string(src.value), "project://assets/art/icon.png");
}

#[test]
fn an_import_cascades_where_its_link_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        concat!(
            "<style>.main { width: 1px; }</style>\n",
            "<link rel=acacia-component href=controls/card.html>\n",
            "<link rel=stylesheet href=theme.css>\n",
            "<link rel=acacia-component href=controls/badge.html>\n",
            "<style>.main { width: 4px; }</style>\n",
            "<x-card></x-card>"
        ),
    );
    write(
        root,
        "controls/card.html",
        concat!(
            "<link rel=stylesheet href=card.css>\n",
            "<link rel=acacia-component href=badge.html>\n",
            "<style>.card { width: 3px; }</style>\n",
            "<acacia-component name=x-card><div class=card><x-badge></x-badge></div></acacia-component>"
        ),
    );
    write(
        root,
        "controls/badge.html",
        concat!(
            "<style>.badge { width: 2px; } @keyframes pulse { to { opacity: 0; } }</style>\n",
            "<acacia-component name=x-badge><span class=badge></span></acacia-component>"
        ),
    );
    let document = compile(root).unwrap();

    let rules: Vec<(String, String)> = document
        .rules()
        .iter()
        .map(|rule| (rule.selector.to_string(), rule.declarations[0].value.css().to_string()))
        .collect();
    assert_eq!(
        rules,
        [
            (".main".to_owned(), "1px".to_owned()),
            (".badge".to_owned(), "2px".to_owned()),
            (".card".to_owned(), "3px".to_owned()),
            (".main".to_owned(), "4px".to_owned()),
        ],
        "an import's styles sit at its first link, its own imports inside it, and nowhere else"
    );
    assert_eq!(
        links(&document),
        [("controls/card.css", 1, 0, 0), ("theme.css", 3, 1, 0)]
    );
}

#[test]
fn errors_at_matching_lines_in_different_files_are_not_deduplicated() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        "<link rel=acacia-component href=a.html><link rel=acacia-component href=b.html><x-a></x-a><x-b></x-b>",
    );
    for name in ["a", "b"] {
        write(
            root,
            &format!("{name}.html"),
            &format!("<acacia-component name=x-{name}>\n<marquee>bad</marquee>\n</acacia-component>"),
        );
    }
    let errors = compile(root).unwrap_err();
    assert_eq!(errors.errors().len(), 2);
    for (error, name) in errors.errors().iter().zip(["a.html", "b.html"]) {
        assert_eq!(error.line(), 2);
        assert!(error.document.as_deref().unwrap().ends_with(name));
    }
}

#[test]
fn missing_files_and_cycles_name_the_importing_file_and_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        "<html>\n<link rel=acacia-component href=missing.html>\n</html>",
    );
    let missing = compile(root).unwrap_err();
    let [error] = missing.errors() else {
        panic!("expected one missing-import error, got {missing}");
    };
    assert_eq!(error.line(), 2);
    assert!(
        error.document.as_deref().is_some_and(|doc| doc.ends_with("main.html")),
        "{error:?}"
    );
    assert!(
        matches!(error.kind, UICompileErrorKind::InvalidSourceImport { .. }),
        "{error:?}"
    );
    write(root, "missing.html", "<link rel=acacia-component href=main.html>");
    let cycle = compile(root).unwrap_err();
    assert!(cycle.to_string().contains("missing.html"));
    assert!(cycle.to_string().contains("cycle"));
}

#[test]
fn imported_visible_roots_are_refused_and_raw_imports_do_not_compile() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "main.html", "<link rel=acacia-component href=card.html>");
    write(dir.path(), "card.html", "<div>unmounted content</div>");
    assert!(
        compile(dir.path())
            .unwrap_err()
            .to_string()
            .contains("component files may contain")
    );
    let errors = compile_ui_document(
        "main.html",
        "<link rel=acacia-component href=card.html>",
        &assemble_authoring_manifest(&[]).unwrap(),
    )
    .unwrap_err();
    assert!(errors.to_string().contains("load linked component files"));
}

#[test]
fn imported_component_rebases_an_inline_material_and_compiles_css_material() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "main.html",
        concat!(
            "<link rel=acacia-component href=components/card.html>",
            "<style>.panel { -acacia-material: url(\"shaders/fx.acaciadata\"); -acacia-material-mix: 0.5; }</style>",
            "<x-card></x-card><div class=panel></div>",
        ),
    );
    write(
        dir.path(),
        "components/card.html",
        concat!(
            r#"<acacia-component name=x-card>"#,
            r#"<div style='-acacia-material: url("shaders/card.acaciadata")'></div>"#,
            "</acacia-component>",
        ),
    );
    let document = compile(dir.path()).expect("inline and stylesheet materials compile");
    let inline_materials: Vec<&str> = document
        .nodes()
        .iter()
        .filter_map(|node| match &node.kind {
            acacia_ui_core::compiled::CompiledNodeKind::Element(el) => Some(el),
            _ => None,
        })
        .flat_map(|el| el.inline_style.iter())
        .filter(|decl| decl.value.written_as() == "-acacia-material")
        .map(|decl| decl.value.css())
        .collect();
    assert_eq!(inline_materials, [r#"url("components/shaders/card.acaciadata")"#]);
    assert_eq!(document.rules().len(), 1);
    assert_eq!(document.rules()[0].declarations.len(), 2);
}

#[test]
fn imported_component_rebases_inline_style_urls_and_compiles_css_cues() {
    let dir = tempfile::tempdir().unwrap();
    let asset_id = acacia_core::AssetId::from_stable_name("audio/hover.wav");
    write(
        dir.path(),
        "main.html",
        &format!(
            concat!(
                "<link rel=acacia-component href=components/btn.html>",
                "<style>",
                "button {{ -acacia-audio-cue-volume: 0.6; -acacia-audio-cue-click: url(\"sfx/click.wav\") 0.5; }}",
                "button:hover {{ -acacia-audio-cue-pointerenter: url(\"asset:{}\") 0.8; }}",
                "</style>",
                "<x-btn></x-btn><button style='-acacia-audio-cue-pointerdown: url(sfx/press.wav)'></button>",
            ),
            asset_id
        ),
    );
    write(
        dir.path(),
        "components/btn.html",
        r#"<acacia-component name="x-btn"><button style='-acacia-audio-cue-click: url("sfx/card_click.wav") 0.4'></button></acacia-component>"#,
    );
    let document = compile(dir.path()).expect("inline and stylesheet audio cues compile");
    let inline_cues: Vec<&str> = document
        .nodes()
        .iter()
        .filter_map(|node| match &node.kind {
            acacia_ui_core::compiled::CompiledNodeKind::Element(el) => Some(el),
            _ => None,
        })
        .flat_map(|el| el.inline_style.iter())
        .filter(|decl| {
            decl.value.written_as() == "-acacia-audio-cue-click"
                || decl.value.written_as() == "-acacia-audio-cue-pointerdown"
        })
        .map(|decl| decl.value.css())
        .collect();
    assert!(inline_cues.contains(&r#"url("components/sfx/card_click.wav") 0.4"#));
    assert!(inline_cues.contains(&"url(sfx/press.wav)"));
    assert_eq!(document.rules().len(), 2);
}

#[test]
fn a_component_href_must_be_a_relative_file_path() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "card.html",
        "<acacia-component name=x-card><div></div></acacia-component>",
    );
    // card.html exists, so only the form of the href can refuse these.
    for href in ["", "card.html#top", "card.html?v=1", "project:card.html"] {
        write(
            dir.path(),
            "main.html",
            &format!("<html>\n<link rel=acacia-component href=\"{href}\">\n</html>"),
        );
        let errors = load_ui_source(&dir.path().join("main.html")).expect_err(href);
        let [error] = errors.errors() else {
            panic!("one link is refused, got {errors}");
        };
        assert_eq!(
            error.kind,
            UICompileErrorKind::InvalidSourceImport {
                reason: "component href must be a relative file path".to_owned()
            },
            "{href:?}"
        );
        assert_eq!(error.line(), 2, "{href:?}");
    }
}

#[test]
fn source_document_returns_paths_by_index_and_none_out_of_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        "<link rel=acacia-component href=controls/card.html><x-card></x-card>",
    );
    write(
        root,
        "controls/card.html",
        "<acacia-component name=x-card><div></div></acacia-component>",
    );
    let source = load_ui_source(&root.join("main.html")).unwrap();
    let entry = root.join("main.html").canonicalize().unwrap();
    let card = root.join("controls/card.html").canonicalize().unwrap();
    assert_eq!(source.document(0), Some(entry.to_string_lossy().as_ref()));
    assert_eq!(source.document(1), Some(card.to_string_lossy().as_ref()));
    assert_eq!(source.document(2), None);
}

#[test]
fn imported_component_keeps_root_and_fragment_resource_hrefs_unrebased() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "main.html",
        "<link rel=acacia-component href=controls/card.html><x-card></x-card>",
    );
    write(
        root,
        "controls/card.html",
        concat!(
            "<style>@font-face { font-family: Icons; src: url(\"#local\"); }</style>\n",
            "<link rel=stylesheet href=/shared/theme.css>\n",
            "<acacia-component name=x-card><div></div></acacia-component>",
        ),
    );
    let document = compile(root).unwrap();
    assert_eq!(links(&document), [("/shared/theme.css", 0, 0, 1)]);
    assert_eq!(document.string(document.font_faces()[0].src), "#local");
}
