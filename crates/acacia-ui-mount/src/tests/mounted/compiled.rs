use acacia_binary::typed_payload;
use acacia_core::{Asset, AssetId};
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_api::{UIAuthoringDigest, UIBindingId, UIPropertyId, merge_authoring_fragments};
use acacia_ui_style::{
    CssProperty, Declaration, MediaEnvironment, Viewport, parse_container_condition, parse_inline_style,
    parse_media_condition, parse_stylesheet,
};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use tracing::field::Field;
use tracing::subscriber::{DefaultGuard, set_default};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use crate::DomTree;
use crate::MountedUIInstance;
use crate::mounted::compiled::{UIBinding, UIBindingSlot, UITextSlot};
use acacia_ui_core::CompiledUIDocumentLoader;
use acacia_ui_core::authoring::core_authoring_fragment;
use acacia_ui_core::compiled::{
    COMPILED_UI_DOCUMENT_SCHEMA_VERSION, CompiledAttribute, CompiledBinding, CompiledBindingKind, CompiledBindingSlot,
    CompiledElement, CompiledNode, CompiledNodeId, CompiledNodeKind, CompiledPackageRequirement, CompiledSource,
    CompiledStringId, CompiledStringsBuilder, CompiledStyleRule, CompiledStylesheetLink, CompiledTextSlot,
    CompiledUIDocument, CompiledUIDocumentParts,
};

/// The one rule the fixture document carries, as its author wrote it.
const RULE: &str = ".a { width: 8px; }";

/// A media condition the fixture can put a rule under.
const CONDITION: &str = "(min-width: 600px)";

/// A container condition the fixture can put a rule under.
const CONTAINER: &str = "card (min-width: 400px)";

const BODY: CompiledNodeId = CompiledNodeId::new(0);
const PANEL: CompiledNodeId = CompiledNodeId::new(1);
const TEXT: CompiledNodeId = CompiledNodeId::new(2);

/// The writer's view of the payload, so a test can write a version the runtime
/// refuses.
#[derive(Serialize)]
struct Payload<'a> {
    schema_version: u32,
    document: &'a CompiledUIDocumentParts,
}

fn digest() -> UIAuthoringDigest {
    merge_authoring_fragments(&[core_authoring_fragment()])
        .expect("the core fragment merges")
        .digest()
}

/// `<body><div id="panel" class="a b" acacia-id="panel" command="--play"
/// style="color: red">hi</div></body>`, with one `<style>` rule and one
/// `<link>`, compiled by hand.
fn parts() -> CompiledUIDocumentParts {
    fixture().parts
}

/// The fixture and the string ids a test needs to refer to it by.
struct Fixture {
    parts: CompiledUIDocumentParts,
    owner: CompiledStringId,
    extension: CompiledStringId,
    /// A binding name, interned in the document's own string table.
    binding: CompiledStringId,
}

fn fixture() -> Fixture {
    let mut strings = CompiledStringsBuilder::new();
    let document = strings.intern("ui/test.html");
    let body = strings.intern("body");
    let div = strings.intern("div");
    let panel = strings.intern("panel");
    let class_a = strings.intern("a");
    let class_b = strings.intern("b");
    let action = strings.intern("command");
    let play = strings.intern("--play");
    let text = strings.intern("hi");
    let selector = acacia_ui_style::parse_selector_list(".a").unwrap().remove(0);
    let href = strings.intern("ui/theme.css");
    let owner = strings.intern("acacia-video");
    let extension = strings.intern("acacia-video.ui");
    let binding = strings.intern("tone");

    let parts = CompiledUIDocumentParts {
        nodes: vec![
            CompiledNode {
                parent: None,
                instance: None,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag: body,
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style: Vec::new(),
                    is_select_picker: false,
                    children: vec![PANEL],
                }),
            },
            CompiledNode {
                parent: Some(BODY),
                instance: None,
                kind: CompiledNodeKind::Element(CompiledElement {
                    tag: div,
                    dom_id: Some(panel),
                    classes: vec![class_a, class_b],
                    local_id: Some(panel),
                    attributes: vec![CompiledAttribute {
                        name: action,
                        value: play,
                    }],
                    inline_style: declarations("color: red"),
                    is_select_picker: false,
                    children: vec![TEXT],
                }),
            },
            CompiledNode {
                parent: Some(PANEL),
                instance: None,
                kind: CompiledNodeKind::Text(text),
            },
        ],
        instances: Vec::new(),
        root: BODY,
        rules: vec![CompiledStyleRule {
            selector,
            order: 0,
            condition: None,
            containers: Vec::new(),
            layer: Vec::new(),
            declarations: rule_declarations(RULE),
        }],
        keyframes: Vec::new(),
        font_faces: Vec::new(),
        layer_order: Vec::new(),
        stylesheet_links: vec![CompiledStylesheetLink {
            href,
            rules: 1,
            keyframes: 0,
            font_faces: 0,
            layers: 0,
        }],
        local_ids: Vec::new(),
        text_slots: Vec::new(),
        binding_slots: Vec::new(),
        bindings: Vec::new(),
        item_templates: Vec::new(),
        item_bindings: Vec::new(),
        collection_fields: Vec::new(),
        collection_views: Vec::new(),
        tables: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: digest(),
        source: CompiledSource {
            document,
            locations: vec![acacia_ui_core::compiled::CompiledSourceLocation { document, line: 1 }; 3],
        },
        strings: strings.finish(),
    };
    Fixture {
        parts,
        owner,
        extension,
        binding,
    }
}

fn declarations(style: &str) -> Vec<Declaration> {
    parse_inline_style(style)
}

/// The declarations the compiler writes for a rule: the ones the style parser
/// read out of that rule's source, the places they were written included.
fn rule_declarations(css: &str) -> Vec<Declaration> {
    let stylesheet = parse_stylesheet(css).expect("the fixture parses");
    stylesheet.rules.into_iter().next().unwrap().declarations
}

fn document(parts: CompiledUIDocumentParts) -> CompiledUIDocument {
    CompiledUIDocument::new(parts).expect("the parts describe a document")
}

fn load(bytes: &[u8]) -> Result<CompiledUIDocument, acacia_loader::error::AssetError> {
    load_as(AssetId::new(), bytes)
}

fn load_as(id: AssetId, bytes: &[u8]) -> Result<CompiledUIDocument, acacia_loader::error::AssetError> {
    let mut ctx = LoadContext::new(id);
    CompiledUIDocumentLoader.load(bytes, &mut ctx)
}

/// Every `ERROR` event written on this thread, with its target, so a
/// diagnostic is asserted on rather than eyeballed.
#[derive(Clone, Default)]
struct ErrorCapture {
    events: Arc<Mutex<Vec<String>>>,
}

impl ErrorCapture {
    fn lines(&self) -> Vec<String> {
        self.events.lock().expect("no test panicked holding it").clone()
    }
}

impl<S: Subscriber> Layer<S> for ErrorCapture {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if *event.metadata().level() != tracing::Level::ERROR {
            return;
        }
        struct Visit(String);
        impl tracing::field::Visit for Visit {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write as _;
                let _ = write!(self.0, "{}={:?} ", field.name(), value);
            }
        }
        let mut visit = Visit(String::new());
        event.record(&mut visit);
        let line = format!("{} {}", event.metadata().target(), visit.0);
        self.events.lock().expect("no test panicked holding it").push(line);
    }
}

/// Captures errors for as long as the returned guard lives. The default is
/// per-thread, so tests running beside this one are unaffected.
fn capture_errors() -> (ErrorCapture, DefaultGuard) {
    let capture = ErrorCapture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    let guard = set_default(subscriber);
    (capture, guard)
}

#[test]
fn the_projected_dom_carries_the_identity_the_compiler_resolved() {
    let compiled = document(parts());
    let (world, projected) = mount(&compiled);
    let views = crate::ecs_dom::UIWorldViews::new(&world);
    let tree = views.tree(&projected);

    let body_entity = projected.root();
    assert_eq!(tree.tag(body_entity), "body");
    let panel_entity = tree.children(body_entity)[0];
    let panel = world.get::<crate::components::UIElement>(panel_entity).unwrap();
    assert_eq!(panel.tag, "div");
    assert_eq!(panel.id.as_deref(), Some("panel"));
    assert_eq!(panel.authored_classes, vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(panel.local_id.as_deref(), Some("panel"));
    assert_eq!(panel.authored_attribute("command"), Some("--play"));
    // The structural attributes are the typed slots above, not attributes a
    // consumer has to split or reparse.
    assert_eq!(panel.authored_attribute("class"), None);
    assert_eq!(panel.authored_attribute("style"), None);
    assert_eq!(panel.authored_attributes.len(), 1);
    let text_entity = tree.children(panel_entity)[0];
    assert_eq!(tree.text(text_entity), Some("hi"));
    assert_eq!(tree.children(panel_entity), &[text_entity]);
    assert_eq!(tree.parent(text_entity), Some(panel_entity));
}

#[test]
fn inline_declarations_reach_the_cascade_without_being_reparsed() {
    let compiled = document(parts());
    let (world, projected) = mount(&compiled);
    let panel_entity = projected.find_authored_node(&world, "panel").unwrap();
    let panel = world.get::<crate::components::UIElement>(panel_entity).unwrap();

    let inline = &panel.authored_inline_style;
    assert_eq!(inline.len(), 1);
    assert!(matches!(inline[0].parsed(), Some(CssProperty::Color(_))));
}

#[test]
fn compiled_rules_rebuild_the_stylesheet_the_author_wrote() {
    let compiled = document(parts());
    let (_world, projected) = mount(&compiled);

    let expected = parse_stylesheet(RULE).expect("the fixture parses");
    let empty = parse_stylesheet("").expect("nothing parses");
    assert_eq!(
        projected.stylesheets,
        vec![expected, empty.clone(), empty],
        "the rule above the fixture's link, the link's place, and the empty run after it"
    );
    let links: Vec<&str> = projected
        .document
        .stylesheet_links()
        .iter()
        .map(|link| projected.document.string(link.href))
        .collect();
    assert_eq!(links, vec!["ui/theme.css"]);
}

#[test]
fn inline_styles_split_into_runs_at_each_stylesheet_link() {
    let compiled = crate::test_support::compile(concat!(
        "<!DOCTYPE html><html><head>",
        "<style>.a { width: 1px; } @keyframes one { to { opacity: 0; } }</style>",
        "<link rel=\"stylesheet\" href=\"theme.css\">",
        "<style>.b { width: 2px; } .c { width: 3px; } @font-face { font-family: Body; src: url(body.ttf); }</style>",
        "<link rel=\"stylesheet\" href=\"late.css\">",
        "</head><body></body></html>"
    ));
    let (_world, projected) = mount(&compiled);

    let runs: Vec<(usize, usize, usize)> = projected
        .stylesheets
        .iter()
        .map(|sheet| (sheet.rules.len(), sheet.keyframes.len(), sheet.font_faces.len()))
        .collect();
    assert_eq!(
        runs,
        [(1, 1, 0), (0, 0, 0), (2, 0, 1), (0, 0, 0), (0, 0, 0)],
        "each run holds the inline styles between two links, with each link's place empty until its sheet loads"
    );
    assert_eq!(projected.stylesheet_link_slots, [None, None]);
    assert_eq!(projected.inline_stylesheets().count(), 3);
}

#[test]
fn a_compiled_rule_is_rebuilt_under_the_condition_it_was_written_in() {
    let fixture = fixture();
    let mut parts = fixture.parts;
    parts.rules[0].condition = Some(parse_media_condition(CONDITION).unwrap());
    let (_world, projected) = mount(&document(parts));

    let rule = &projected.stylesheets[0].rules[0];
    assert!(rule.applies_in(MediaEnvironment {
        viewport: Viewport {
            width: 800.0,
            height: 600.0,
        },
        ..Default::default()
    }));
    assert!(
        !rule.applies_in(MediaEnvironment::default()),
        "the rule is written for one surface, not for every surface"
    );
}

#[test]
fn a_compiled_rule_is_rebuilt_under_the_container_it_was_written_in() {
    let fixture = fixture();
    let mut parts = fixture.parts;
    parts.rules[0].containers = vec![parse_container_condition(CONTAINER).unwrap()];
    let (_world, projected) = mount(&document(parts));

    let rule = &projected.stylesheets[0].rules[0];
    assert_eq!(
        rule.containers.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [CONTAINER],
        "a stored container condition comes back asking what it was written with"
    );
}

#[test]
fn a_document_carries_the_packages_a_runtime_must_have_registered() {
    let fixture = fixture();
    let mut parts = fixture.parts;
    parts.packages = vec![CompiledPackageRequirement {
        owner: fixture.owner,
        schema_version: 3,
        runtime_extension: Some(fixture.extension),
    }];

    let (_world, projected) = mount(&document(parts));
    let compiled = projected.document();
    let package = &compiled.packages()[0];
    assert_eq!(compiled.string(package.owner), "acacia-video");
    assert_eq!(package.schema_version, 3);
    assert_eq!(
        package.runtime_extension.map(|id| compiled.string(id)),
        Some("acacia-video.ui")
    );
}

#[test]
fn the_loader_reads_the_bytes_an_import_wrote() {
    let compiled = document(parts());
    let loaded = load(&compiled.to_bytes()).expect("compiled bytes load");

    assert_eq!(loaded.nodes().len(), 3);
    assert_eq!(
        loaded
            .element(PANEL)
            .and_then(|element| element.dom_id)
            .map(|id| loaded.string(id)),
        Some("panel")
    );
    assert_eq!(CompiledUIDocumentLoader.extensions(), &["html"]);
}

#[test]
fn bytes_from_another_schema_version_do_not_load() {
    let parts = parts();
    let bytes = typed_payload::encode(
        CompiledUIDocument::TYPE_NAME,
        &Payload {
            schema_version: COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1,
            document: &parts,
        },
    )
    .unwrap();

    let Err(error) = load(&bytes) else {
        panic!("a document from another schema version is refused");
    };
    assert!(
        error.to_string().contains(&format!(
            "compiled ui document: unsupported version {}; expected {COMPILED_UI_DOCUMENT_SCHEMA_VERSION}",
            COMPILED_UI_DOCUMENT_SCHEMA_VERSION + 1
        )),
        "the refusal names the version: {error}"
    );
}

/// Bytes that will not read are the end of the road for the canvas that asked
/// for them: it never mounts, and a canvas that never mounts draws nothing.
/// The asset server reports a decoder refusal once, using the same diagnostic
/// path as activation and ordinary asynchronous loading.
#[test]
fn bytes_that_will_not_read_are_reported_with_the_reason_the_caller_gets() {
    let id = AssetId::new();
    let (errors, _guard) = capture_errors();

    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(CompiledUIDocumentLoader);
    let handle =
        server.load_from_bytes::<CompiledUIDocument>(id, b"<!DOCTYPE html><html><body><div>hi</div></body></html>");
    let error = handle.error().expect("the runtime reads compiled bytes, not markup");
    server.drain_events();

    let lines = errors.lines();
    assert_eq!(lines.len(), 1, "the refusal is written once: {lines:?}");
    let line = &lines[0];
    assert!(
        line.starts_with("acacia_loader::"),
        "the shared loader reports the refusal: {line}"
    );
    assert!(line.contains(&id.to_string()), "the line names which document: {line}");
    let acacia_loader::error::AssetError::Deserialize(reason) = error.as_ref() else {
        panic!("unreadable bytes are a deserialize failure, not {error}");
    };
    assert!(
        line.contains(reason.as_str()),
        "the line carries the same reason the caller was handed ({reason}): {line}"
    );
}

/// The line above is a diagnostic, not a trace: a document that reads is not
/// worth a word, so a log with one in it names a document that is actually
/// broken.
#[test]
fn bytes_an_import_wrote_are_read_without_a_word() {
    let bytes = document(parts()).to_bytes();
    let (errors, _guard) = capture_errors();

    load(&bytes).expect("the bytes an import wrote are a document");

    assert!(errors.lines().is_empty(), "{:?}", errors.lines());
}

#[test]
fn authored_markup_is_not_a_document() {
    let Err(error) = load(b"<!DOCTYPE html><html><body><div>hi</div></body></html>") else {
        panic!("the runtime reads compiled bytes, not markup");
    };
    assert!(
        matches!(error, acacia_loader::error::AssetError::Deserialize(ref message) if !message.is_empty()),
        "{error}"
    );
}

/// The compiled table is document order, and the projection is that table: a
/// node keeps its index, so a slot the compiler wrote still names the element
/// and the run it was written for.
#[test]
fn the_projection_keeps_node_indices_and_the_text_slots_that_name_them() {
    let mut parts = parts();
    parts.text_slots = vec![CompiledTextSlot {
        element: PANEL,
        text: Some(TEXT),
    }];
    let (world, projected) = mount(&document(parts));
    let nodes = crate::ecs_dom::collect_pre_order(&world, projected.root());
    assert_eq!(nodes.len(), 3);
    let [body_entity, panel_entity, text_entity] = [nodes[0], nodes[1], nodes[2]];
    let views = crate::ecs_dom::UIWorldViews::new(&world);
    let tree = views.tree(&projected);

    assert_eq!(tree.tag(body_entity), "body");
    assert_eq!(tree.id(panel_entity), Some("panel"));
    assert_eq!(tree.text(text_entity), Some("hi"));

    let slot = UITextSlot {
        element: panel_entity,
        text: Some(text_entity),
    };
    assert_eq!(projected.text_slots, vec![slot]);
    assert_eq!(projected.text_slot(panel_entity), Some(slot));
    assert_eq!(
        projected.text_slot(body_entity),
        None,
        "an element the compiler wrote no slot for has none here either"
    );
}

/// A binding reaches the element it drives the same way: the slot table is
/// carried over as it was compiled, and each binding names the entity the
/// projection spawned the compiled element as.
#[test]
fn the_projection_carries_the_binding_slots_and_what_they_drive() {
    let fixture = fixture();
    let mut parts = fixture.parts;
    parts.binding_slots = vec![CompiledBindingSlot {
        id: UIBindingId::from_name("tone"),
        name: fixture.binding,
        kind: CompiledBindingKind::Text,
    }];
    parts.bindings = vec![CompiledBinding {
        element: PANEL,
        target: acacia_ui_core::CompiledBindingTarget::Property(UIPropertyId::CLASS),
        slot: 0,
        inverted: false,
    }];
    let (world, projected) = mount(&document(parts));
    let panel_entity = projected.find_authored_node(&world, "panel").unwrap();

    let slot = UIBindingSlot {
        id: UIBindingId::from_name("tone"),
        name: "tone".to_owned(),
        kind: CompiledBindingKind::Text,
    };
    assert_eq!(projected.binding_slots, vec![slot.clone()]);
    assert_eq!(
        projected.binding_slot(UIBindingId::from_name("tone")),
        Some((0, &slot)),
        "a consumer reaches the slot by the name the document was authored with"
    );
    assert_eq!(projected.binding_slot(UIBindingId::from_name("other")), None);
    assert_eq!(
        projected.bindings_of(0).collect::<Vec<_>>(),
        [&UIBinding {
            element: panel_entity,
            target: acacia_ui_core::CompiledBindingTarget::Property(UIPropertyId::CLASS),
            slot: 0,
            inverted: false,
        }],
        "the binding names the entity the projection spawned the element as"
    );
    assert_eq!(projected.bindings_of(1).count(), 0);
}

/// A document the runtime built itself answers the slot question with the same
/// rule the compiler used, so a projection is writable exactly where authored
/// markup of the same shape would be.
#[test]
fn compiled_fixtures_mount_the_declared_writable_slots() {
    let mut dom = DomTree::new();
    let root = dom.root;
    let label = dom.add_node(root, "span");
    dom.add_text(label, "hi");
    dom.add_node(root, "div");
    let mixed = dom.add_node(root, "div");
    dom.add_text(mixed, "before");
    dom.add_node(mixed, "span");

    let (world, built) = mount(&crate::test_support::from_dom(dom, Vec::new()));
    let views = crate::ecs_dom::UIWorldViews::new(&world);
    let tree = views.tree(&built);
    let root_entity = built.root();
    let root_children = tree.children(root_entity);
    let label_entity = root_children[0];
    let run_entity = tree.children(label_entity)[0];
    let empty_entity = root_children[1];
    let mixed_entity = root_children[2];

    assert_eq!(
        built.text_slot(label_entity),
        Some(UITextSlot {
            element: label_entity,
            text: Some(run_entity)
        })
    );
    assert_eq!(
        built.text_slot(empty_entity),
        Some(UITextSlot {
            element: empty_entity,
            text: None
        }),
        "an element authored empty holds its text itself"
    );
    assert_eq!(
        built.text_slot(mixed_entity),
        None,
        "an element with mixed content has no single run a write could replace"
    );
    assert_eq!(built.text_slot(root_entity), None);
    assert_eq!(built.text_slot(run_entity), None, "a text node is not an element");
}

fn mount(compiled: &CompiledUIDocument) -> (acacia_ecs::World, MountedUIInstance) {
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let instance = MountedUIInstance::mount(&mut world, canvas, Arc::new(compiled.clone()), None);
    (world, instance)
}

#[test]
fn a_binding_table_change_remounts_even_when_nodes_and_rules_are_identical() {
    let fixture = fixture();
    let mut parts = fixture.parts;
    let old = UIBindingId::from_name("tone");
    let new = UIBindingId::from_name("acacia-video");
    parts.binding_slots.push(CompiledBindingSlot {
        id: old,
        name: fixture.binding,
        kind: CompiledBindingKind::Boolean,
    });
    parts.bindings.push(CompiledBinding {
        element: PANEL,
        target: acacia_ui_core::CompiledBindingTarget::Property(UIPropertyId::ENABLED),
        slot: 0,
        inverted: false,
    });
    let before = document(parts.clone());
    let (mut world, mut mounted) = mount(&before);
    let panel = mounted.find_authored_node(&world, "panel").unwrap();
    let handle = mounted.identify(panel);
    crate::set_presentation_binding(&mut world, &mut mounted, old, crate::UIBindingValue::boolean(false)).unwrap();
    parts.binding_slots[0].id = new;
    parts.binding_slots[0].name = fixture.owner;
    let after = document(parts);
    assert_eq!(before.nodes(), after.nodes());
    assert_eq!(before.rules(), after.rules());
    let _ = crate::systems::replace_canvas_state_document(&mut world, &mut mounted, &after);
    assert!(mounted.resolve(&world, handle).is_err());
    assert!(
        crate::set_presentation_binding(&mut world, &mut mounted, old, crate::UIBindingValue::boolean(true)).is_err()
    );
    assert!(
        crate::set_presentation_binding(&mut world, &mut mounted, new, crate::UIBindingValue::boolean(false)).unwrap()
    );
}
