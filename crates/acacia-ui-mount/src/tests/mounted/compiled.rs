use std::sync::{Arc, Mutex};

use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_node::{NodeAsset, NodeAssetLoader, NodeInstanceSource};
use acacia_ui_api::{UIAuthoringDigest, UIBindingId, UIPropertyId, merge_authoring_fragments};
use acacia_ui_core::authoring::core_authoring_fragment;
use acacia_ui_core::node_document::{
    UI_NODE_NAMESPACE, UIBindingKind, UIBindingSlotDef, UIBindingTarget, UIElementBinding, UIElementNode, UINode,
    UINodeDocument, UINodeKind, UIPackageRequirement, UISourceLocation, UIStyleEntry,
};
use acacia_ui_style::{CssProperty, MediaEnvironment, Viewport, parse_stylesheet};
use tracing::field::Field;
use tracing::subscriber::DefaultGuard;
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use uuid::Uuid;

use crate::DomTree;
use crate::MountedUIInstance;
use crate::mounted::compiled::{UIBinding, UIBindingSlot, UITextSlot};

const RULE: &str = ".a { width: 8px; }";
const CONDITION: &str = "(min-width: 600px)";
const CONTAINER: &str = "card (min-width: 400px)";

fn body_id() -> Uuid {
    Uuid::new_v5(&UI_NODE_NAMESPACE, b"mounted-test:body")
}
fn panel_id() -> Uuid {
    Uuid::new_v5(&UI_NODE_NAMESPACE, b"mounted-test:panel")
}
fn text_id() -> Uuid {
    Uuid::new_v5(&UI_NODE_NAMESPACE, b"mounted-test:text")
}

fn digest() -> UIAuthoringDigest {
    merge_authoring_fragments(&[core_authoring_fragment()])
        .expect("the core fragment merges")
        .digest()
}

fn doc_fixture() -> UINodeDocument {
    let loc = UISourceLocation {
        document: "ui/test.html".to_owned(),
        line: 1,
    };
    UINodeDocument {
        root: body_id(),
        nodes: vec![
            UINode {
                id: body_id(),
                parent: None,
                instance: None,
                source: loc.clone(),
                kind: UINodeKind::Element(UIElementNode {
                    tag: "body".to_owned(),
                    dom_id: None,
                    classes: Vec::new(),
                    local_id: None,
                    attributes: Vec::new(),
                    inline_style_css: None,
                    is_select_picker: false,
                    children: vec![panel_id()],
                }),
            },
            UINode {
                id: panel_id(),
                parent: Some(body_id()),
                instance: None,
                source: loc.clone(),
                kind: UINodeKind::Element(UIElementNode {
                    tag: "div".to_owned(),
                    dom_id: Some("panel".to_owned()),
                    classes: vec!["a".to_owned(), "b".to_owned()],
                    local_id: Some("panel".to_owned()),
                    attributes: vec![("command".to_owned(), "--play".to_owned())],
                    inline_style_css: Some("color: red".to_owned()),
                    is_select_picker: false,
                    children: vec![text_id()],
                }),
            },
            UINode {
                id: text_id(),
                parent: Some(panel_id()),
                instance: None,
                source: loc,
                kind: UINodeKind::Text("hi".to_owned()),
            },
        ],
        instances: Vec::new(),
        styles: vec![
            UIStyleEntry::Inline(RULE.to_owned()),
            UIStyleEntry::Link("ui/theme.css".to_owned()),
        ],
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
        source_document: "ui/test.html".to_owned(),
    }
}

fn asset(doc: &UINodeDocument) -> NodeAsset {
    doc.to_node_asset().expect("fixture node asset encodes")
}

fn load(bytes: &[u8]) -> Result<NodeAsset, acacia_loader::error::AssetError> {
    let mut ctx = LoadContext::new(AssetId::new());
    NodeAssetLoader.load(bytes, &mut ctx)
}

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

fn capture_errors() -> (ErrorCapture, DefaultGuard) {
    let capture = ErrorCapture::default();
    let subscriber = tracing_subscriber::registry().with(capture.clone());
    let guard = acacia_tracing_test_support::set_subscriber(subscriber);
    (capture, guard)
}

fn mount(compiled: &NodeAsset) -> (acacia_ecs::World, MountedUIInstance) {
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let instance = MountedUIInstance::mount(&mut world, canvas, Arc::new(compiled.clone()), None);
    (world, instance)
}

#[test]
fn the_projected_dom_carries_the_identity_the_compiler_resolved() {
    let compiled = asset(&doc_fixture());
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
    assert_eq!(panel.authored_attribute("class"), None);
    assert_eq!(panel.authored_attribute("style"), None);
    assert_eq!(panel.authored_attributes.len(), 1);
    let text_entity = tree.children(panel_entity)[0];
    assert_eq!(tree.text(text_entity), Some("hi"));
    assert_eq!(tree.children(panel_entity), &[text_entity]);
    assert_eq!(tree.parent(text_entity), Some(panel_entity));
}

#[test]
fn component_expansions_attach_node_instance_source_at_mount() {
    let compiled = crate::test_support::compile(concat!(
        "<!DOCTYPE html><html><body>",
        "<acacia-component name=\"x-badge\"><span id=\"b\">ready</span></acacia-component>",
        "<x-badge></x-badge>",
        "</body></html>"
    ));
    let (world, projected) = mount(&compiled);
    let badge = projected
        .find_authored_node(&world, "b")
        .expect("expanded span mounted");
    let root_source = world
        .get::<NodeInstanceSource>(badge)
        .expect("expanded root carries NodeInstanceSource");
    assert_eq!(root_source.instance_root, badge);
    assert_eq!(root_source.source_path, "tests/document.html#x-badge");
    let text_child = crate::ecs_dom::UIWorldViews::new(&world)
        .tree(&projected)
        .children(badge)[0];
    let child_source = world
        .get::<NodeInstanceSource>(text_child)
        .expect("descendant carries NodeInstanceSource");
    assert_eq!(child_source.instance_root, badge);
    assert_eq!(child_source.source_path, "tests/document.html#x-badge");
}

#[test]
fn inline_declarations_reach_the_cascade() {
    let compiled = asset(&doc_fixture());
    let (world, projected) = mount(&compiled);
    let panel_entity = projected.find_authored_node(&world, "panel").unwrap();
    let panel = world.get::<crate::components::UIElement>(panel_entity).unwrap();

    let inline = &panel.authored_inline_style;
    assert_eq!(inline.len(), 1);
    assert!(matches!(inline[0].parsed(), Some(CssProperty::Color(_))));
}

#[test]
fn compiled_rules_rebuild_the_stylesheet_the_author_wrote() {
    let compiled = asset(&doc_fixture());
    let (_world, projected) = mount(&compiled);

    let expected = parse_stylesheet(RULE).expect("the fixture parses");
    let empty = parse_stylesheet("").expect("nothing parses");
    assert_eq!(
        projected.stylesheets,
        vec![expected, empty.clone(), empty],
        "the rule above the fixture's link, the link's place, and the empty run after it"
    );
    assert_eq!(projected.ui_document().stylesheet_links(), vec!["ui/theme.css"]);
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
    let mut doc = doc_fixture();
    doc.styles[0] = UIStyleEntry::Inline(format!("@media {CONDITION} {{ {RULE} }}"));
    let (_world, projected) = mount(&asset(&doc));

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
    let mut doc = doc_fixture();
    doc.styles[0] = UIStyleEntry::Inline(format!("@container {CONTAINER} {{ {RULE} }}"));
    let (_world, projected) = mount(&asset(&doc));

    let rule = &projected.stylesheets[0].rules[0];
    assert_eq!(
        rule.containers.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [CONTAINER],
        "a stored container condition comes back asking what it was written with"
    );
}

#[test]
fn a_document_carries_the_packages_a_runtime_must_have_registered() {
    let mut doc = doc_fixture();
    doc.packages = vec![UIPackageRequirement {
        owner: "acacia-video".to_owned(),
        schema_version: 3,
        runtime_extension: Some("acacia-video.ui".to_owned()),
    }];

    let (_world, projected) = mount(&asset(&doc));
    let package = &projected.ui_document().packages[0];
    assert_eq!(package.owner, "acacia-video");
    assert_eq!(package.schema_version, 3);
    assert_eq!(package.runtime_extension.as_deref(), Some("acacia-video.ui"));
}

#[test]
fn the_loader_reads_the_bytes_an_import_wrote() {
    let bytes = doc_fixture().to_node_bytes().expect("node bytes encode");
    let loaded = load(&bytes).expect("compiled node bytes load");
    let decoded = UINodeDocument::from_node_asset(&loaded).expect("UI node document decodes");

    assert_eq!(decoded.nodes.len(), 3);
    assert_eq!(
        decoded
            .element(panel_id())
            .and_then(|element| element.dom_id.as_deref()),
        Some("panel")
    );
}

#[test]
fn bytes_that_will_not_read_are_reported_with_the_reason_the_caller_gets() {
    let id = AssetId::new();
    let (errors, _guard) = capture_errors();

    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(NodeAssetLoader);
    let handle = server.load_from_bytes::<NodeAsset>(id, b"<!DOCTYPE html><html><body><div>hi</div></body></html>");
    let error = acacia_loader::engine::handle_error(&handle).expect("the runtime reads packed node bytes, not markup");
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

#[test]
fn bytes_an_import_wrote_are_read_without_a_word() {
    let bytes = doc_fixture().to_node_bytes().expect("node bytes encode");
    let (errors, _guard) = capture_errors();

    load(&bytes).expect("the bytes an import wrote are a node asset");

    assert!(errors.lines().is_empty(), "{:?}", errors.lines());
}

#[test]
fn authored_markup_is_not_a_document() {
    let Err(error) = load(b"<!DOCTYPE html><html><body><div>hi</div></body></html>") else {
        panic!("the runtime reads packed node bytes, not markup");
    };
    assert!(
        matches!(error, acacia_loader::error::AssetError::Deserialize(ref message) if !message.is_empty()),
        "{error}"
    );
}

#[test]
fn the_projection_keeps_node_order_and_the_text_slots_that_name_them() {
    let (world, projected) = mount(&asset(&doc_fixture()));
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
        "an element with element children has no writable text slot"
    );
}

#[test]
fn the_projection_carries_the_binding_slots_and_what_they_drive() {
    let mut doc = doc_fixture();
    doc.binding_slots = vec![UIBindingSlotDef {
        id: UIBindingId::from_name("tone"),
        name: "tone".to_owned(),
        kind: UIBindingKind::Text,
    }];
    doc.bindings = vec![UIElementBinding {
        element: panel_id(),
        target: UIBindingTarget::Property(UIPropertyId::CLASS),
        slot: 0,
        inverted: false,
    }];
    let (world, projected) = mount(&asset(&doc));
    let panel_entity = projected.find_authored_node(&world, "panel").unwrap();

    let slot = UIBindingSlot {
        id: UIBindingId::from_name("tone"),
        name: "tone".to_owned(),
        kind: UIBindingKind::Text,
    };
    assert_eq!(projected.declarations.binding_slots, vec![slot.clone()]);
    assert_eq!(
        projected.declarations.binding_slot(UIBindingId::from_name("tone")),
        Some((0, &slot)),
        "a consumer reaches the slot by the name the document was authored with"
    );
    assert_eq!(
        projected.declarations.binding_slot(UIBindingId::from_name("other")),
        None
    );
    assert_eq!(
        projected.bindings_of(0).collect::<Vec<_>>(),
        [&UIBinding {
            element: panel_entity,
            target: UIBindingTarget::Property(UIPropertyId::CLASS),
            slot: 0,
            inverted: false,
        }],
        "the binding names the entity the projection spawned the element as"
    );
    assert_eq!(projected.bindings_of(1).count(), 0);
}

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

#[test]
fn a_binding_table_change_remounts_even_when_nodes_and_rules_are_identical() {
    let mut doc = doc_fixture();
    let old = UIBindingId::from_name("tone");
    let new = UIBindingId::from_name("acacia-video");
    doc.binding_slots.push(UIBindingSlotDef {
        id: old,
        name: "tone".to_owned(),
        kind: UIBindingKind::Boolean,
    });
    doc.bindings.push(UIElementBinding {
        element: panel_id(),
        target: UIBindingTarget::Property(UIPropertyId::ENABLED),
        slot: 0,
        inverted: false,
    });
    let before = asset(&doc);
    let (mut world, mut mounted) = mount(&before);
    let panel = mounted.find_authored_node(&world, "panel").unwrap();
    let handle = panel;
    crate::set_presentation_binding(&mut world, &mut mounted, old, crate::UIBindingValue::boolean(false)).unwrap();
    let mut after_doc = doc.clone();
    after_doc.binding_slots[0].id = new;
    after_doc.binding_slots[0].name = "acacia-video".to_owned();
    let after = asset(&after_doc);
    assert_eq!(doc.nodes, after_doc.nodes);
    assert_eq!(doc.styles, after_doc.styles);
    let _ = crate::systems::replace_canvas_state_document(&mut world, &mut mounted, &after);
    assert!(mounted.resolve(&world, handle).is_err());
    assert!(
        crate::set_presentation_binding(&mut world, &mut mounted, old, crate::UIBindingValue::boolean(true)).is_err()
    );
    assert!(
        crate::set_presentation_binding(&mut world, &mut mounted, new, crate::UIBindingValue::boolean(false)).unwrap()
    );
}
