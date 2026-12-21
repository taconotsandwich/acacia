use std::path::Path;

use acacia_ui_core::node_document::{UINodeDocument, UINodeKind, UIStyleEntry};

use crate::source::load_ui_source;
use crate::{UICompileErrorKind, assemble_authoring_manifest, compile_ui_document, compile_ui_source_document};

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

fn compile(root: &Path) -> Result<UINodeDocument, crate::UICompileErrors> {
    let entry = root.join("main.html");
    let source = load_ui_source(&entry)?;
    compile_ui_source_document(
        &entry.to_string_lossy(),
        &source,
        &assemble_authoring_manifest(&[]).unwrap(),
    )
}

/// Every stylesheet link: its `href` and how many inline rules, `@keyframes`
/// and `@font-face` rules precede it.
fn links(document: &UINodeDocument) -> Vec<(&str, u32, u32, u32)> {
    let mut rules = 0u32;
    let mut keyframes = 0u32;
    let mut font_faces = 0u32;
    let mut out = Vec::new();
    for entry in &document.styles {
        match entry {
            UIStyleEntry::Inline(css) => {
                let (sheet, _) = acacia_ui_style::parse_stylesheet_with_diagnostics(css);
                for rule in sheet.rules.iter() {
                    rules += rule.selectors.len() as u32;
                }
                keyframes += sheet.keyframes.len() as u32;
                font_faces += sheet.font_faces.len() as u32;
            }
            UIStyleEntry::Link(href) => {
                out.push((href.as_str(), rules, keyframes, font_faces));
            }
        }
    }
    out
}

fn rules(document: &UINodeDocument) -> Vec<acacia_ui_style::StyleRule> {
    document
        .parse_inline_stylesheets()
        .into_iter()
        .flat_map(|sheet| sheet.rules.to_vec())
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
    assert_eq!(document.instances.len(), 2);
    let nested = &document.instances[1].source;
    assert!(nested.document.ends_with("controls/card.html"));
    assert_eq!(nested.line, 3);
    for (tag, file, line) in [("span", "controls/badge.html", 2), ("strong", "main.html", 4)] {
        let node = document
            .nodes
            .iter()
            .find_map(|node| match &node.kind {
                UINodeKind::Element(element) if element.tag == tag => Some(node.id),
                _ => None,
            })
            .unwrap();
        let location = document.source_location(node).unwrap();
        assert_eq!(Path::new(&location.document), root.join(file).canonicalize().unwrap());
        assert_eq!(location.line, line);
    }
    assert_eq!(
        UINodeDocument::from_node_bytes(&document.to_node_bytes().unwrap())
            .unwrap()
            .1,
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
    let compiled_rules = rules(&document);
    assert_eq!(compiled_rules.len(), 2);
    assert_eq!(compiled_rules[0].declarations[0].value.css(), "10px");
    assert_eq!(compiled_rules[1].declarations[0].value.css(), "20px");
    assert!(compiled_rules[0].declarations[1].value.css().contains("art/panel.png"));
    let image = document
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            UINodeKind::Element(element) if element.tag == "img" => Some(element),
            _ => None,
        })
        .unwrap();
    assert_eq!(image.attribute("src"), Some("project://assets/art/icon.png"));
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

    let compiled_rules: Vec<(String, String)> = rules(&document)
        .iter()
        .map(|rule| {
            (
                rule.selectors[0].to_string(),
                rule.declarations[0].value.css().to_string(),
            )
        })
        .collect();
    assert_eq!(
        compiled_rules,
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
    let inline_materials: Vec<String> = document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Element(el) => Some(el),
            _ => None,
        })
        .flat_map(|el| el.inline_declarations())
        .filter(|decl| decl.value.written_as() == "-acacia-material")
        .map(|decl| decl.value.css().to_owned())
        .collect();
    assert_eq!(inline_materials, [r#"url("components/shaders/card.acaciadata")"#]);
    let compiled_rules = rules(&document);
    assert_eq!(compiled_rules.len(), 1);
    assert_eq!(compiled_rules[0].declarations.len(), 2);
}

#[test]
fn a_component_href_must_be_a_relative_file_path() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "card.html",
        "<acacia-component name=x-card><div></div></acacia-component>",
    );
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
    let sheets = document.parse_inline_stylesheets();
    assert_eq!(sheets[0].font_faces[0].src, "#local");
}
