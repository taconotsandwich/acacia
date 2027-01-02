//! What an author writes and what the project ships are one document.
//!
//! The editor rewrites source and the import compiles it, so every authoring
//! construct has to survive the whole trip: written as markup, expanded by the
//! compiler, written as the bytes an import ships, and read back the way a
//! runtime loads them. These tests take that trip with the constructs an author
//! combines -- a component with a defaulted parameter, a named slot and a
//! default one, identities inside a component body, writable text, bound
//! values, and an element a package owns -- and then edit the source the way
//! the editor does and take it again.

use acacia_ui_api::UIAuthoringEntryKind;
use acacia_ui_compiler::compile_ui_document;
use acacia_ui_core::{UIBindingKind, UINodeDocument, node_document::UINodeKind};
use uuid::Uuid;

use acacia_ui_editor::ui_document::html_spans::{InsertPosition, delete_element, insert_element, set_text};
use acacia_ui_editor::ui_document::{
    authoring_manifest, edit_ui_element_field, insert_ui_element_template, outline_rows, ui_source,
};

/// What the import calls this document: a project path, because an import
/// names the file it read.
const DOCUMENT_PATH: &str = "assets/ui/hud.html";

fn register_video_authoring() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        acacia_ui_authoring::register_ui_authoring_fragment(acacia_video::video_authoring_fragment);
    });
}

#[test]
fn inserts_video_template_with_tag_class_and_css() {
    register_video_authoring();
    const MARKUP: &str = r#"<!DOCTYPE html><html>
  <head>
    <style>
      #panel { width: 240px; }
    </style>
  </head>
  <body>
    <div acacia-id="panel" id="panel" class="root">
      <label acacia-id="title">Title</label>
      <button acacia-id="start" class="primary">Start</button>
    </div>
  </body>
</html>
"#;
    let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "panel", "video").unwrap();

    assert_eq!(inserted_id, "video");
    // The runtime `<video>` element tag and its authoring class/CSS.
    assert!(edited.contains("acacia-id=\"video\""));
    assert!(edited.contains("<video"));
    assert!(edited.contains("class=\"acacia-ui-video\""));
    assert!(edited.contains(".acacia-ui-video"));

    let inserted = outline_rows(&ui_source(&edited))
        .into_iter()
        .find(|row| row.id == "video")
        .expect("inserted video row");
    assert_eq!(inserted.depth, 1);

    // A `src` can then be set through the standard attribute-edit path the
    // inspector uses, producing the runtime-resolvable `<video src=...>`.
    let with_src = edit_ui_element_field(None, &edited, "video", "attr:src", "clips/intro.gif").unwrap();
    assert!(with_src.contains("src=\"clips/intro.gif\""));
}

/// One authored document holding every construct that has to survive the trip.
/// The doctype, the comment and the stylesheet are here because the editor
/// rewrites this source in place and must leave them exactly as written.
const DOCUMENT: &str = r#"<!doctype html>
<!-- authored hud -->
<html>
  <head>
    <style>
      #hud { width: 320px; }
    </style>
  </head>
  <body>
    <acacia-component name="x-meter">
      <acacia-param name="caption" default="idle"></acacia-param>
      <div acacia-id="frame" class="meter">
        <label acacia-id="reading" acacia-bind-text="status">$caption</label>
        <slot name="readout"></slot>
        <slot></slot>
      </div>
    </acacia-component>
    <div acacia-id="hud" id="hud">
      <x-meter caption="ready">
        
          <input slot="readout" type="range" acacia-id="level" acacia-bind-value="volume">
        
        <video acacia-id="clip" playbackrate="1.5"></video>
      </x-meter>
      <x-meter>
        <label acacia-id="footer">plain</label>
      </x-meter>
    </div>
  </body>
</html>
"#;

/// A line an author adds to the component's body. What the editor inserts is
/// markup, so the fixture states it the way the author would have typed it.
const NOTE: &str = r#"<label acacia-id="note">note</label>"#;

/// The bytes an import would ship for `markup`.
///
/// Nothing here shortcuts the trip: the manifest is the editor's own, which is
/// the importer's assembly, and the compile is the one the import performs.
fn shipped_bytes(markup: &str) -> Vec<u8> {
    register_video_authoring();
    let manifest = authoring_manifest().expect("this build selected the UI package");
    let asset = compile_ui_document(DOCUMENT_PATH, markup, &manifest).expect("the authored document compiles");
    acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&asset))
        .expect("encode compiled UI NodeAsset")
}

/// The document a runtime loads for `markup`: the import's bytes, read back.
fn shipped(markup: &str) -> UINodeDocument {
    UINodeDocument::from_node_bytes(&shipped_bytes(markup))
        .expect("the bytes an import wrote are a document")
        .1
}

/// Every element carrying `acacia-id == name` in document order.
fn local_elements(document: &UINodeDocument, name: &str) -> Vec<Uuid> {
    document
        .nodes
        .iter()
        .filter(|node| matches!(&node.kind, UINodeKind::Element(el) if el.local_id.as_deref() == Some(name)))
        .map(|node| node.id)
        .collect()
}

/// The text each element named `name` carries, one entry per expansion that
/// copied it, in document order. The lookup is the writable text slot, so an
/// empty answer means the element has no text to write rather than no slot.
fn texts_of<'a>(document: &'a UINodeDocument, name: &str) -> Vec<&'a str> {
    local_elements(document, name)
        .into_iter()
        .map(|element| {
            document
                .text_slot(element)
                .and_then(|slot| slot.text)
                .and_then(|text| document.text(text))
                .unwrap_or_default()
        })
        .collect()
}

/// The expansion each element named `name` stands in, as the instance indices
/// on its path, in document order. An identity written inside a component body
/// answers once per expansion, and the path is what tells those answers apart.
fn scopes_of(document: &UINodeDocument, name: &str) -> Vec<Vec<usize>> {
    local_elements(document, name)
        .into_iter()
        .map(|element| {
            document
                .instance_path(element)
                .into_iter()
                .map(|instance_id| {
                    document
                        .instances
                        .iter()
                        .position(|inst| inst.id == instance_id)
                        .expect("instance id present in document")
                })
                .collect()
        })
        .collect()
}

/// The tags of the element children of each element named `name`, in document
/// order. This is what a slot projected: the content a use site wrote, standing
/// where the definition put the slot.
fn children_of<'a>(document: &'a UINodeDocument, name: &str) -> Vec<Vec<&'a str>> {
    local_elements(document, name)
        .into_iter()
        .map(|element| {
            document
                .element(element)
                .expect("an identity names an element")
                .children
                .iter()
                .filter_map(|child| document.element(*child))
                .map(|child| child.tag.as_str())
                .collect()
        })
        .collect()
}

#[test]
fn an_authored_component_expands_into_what_the_import_ships() {
    let document = shipped(DOCUMENT);

    // The parameter: the use site that passed one gets it, and the one that
    // passed nothing gets the default its definition declared. Both answers
    // are read off the writable text slot, which is where the editor writes.
    assert_eq!(
        texts_of(&document, "reading"),
        ["ready", "idle"],
        "the argument reaches the body's text, and the default stands in for it"
    );

    // The identities inside the body are one authored name and one element per
    // expansion, told apart by the instance each stands in.
    assert_eq!(scopes_of(&document, "frame"), [vec![0], vec![1]]);
    assert_eq!(
        document.element_by_local_id("frame"),
        None,
        "an identity written inside a body answers to its expansion, not to the document"
    );
    assert_eq!(
        scopes_of(&document, "hud"),
        [Vec::<usize>::new()],
        "what the author wrote outside a component stands at document scope"
    );

    // The slots: named content reaches the slot that names it, everything else
    // reaches the default one, and a use site fills only its own expansion.
    assert_eq!(
        children_of(&document, "frame"),
        [vec!["label", "input", "video"], vec!["label", "label"]],
        "the definition decides the order and each use site decides the content"
    );
}

#[test]
fn the_bound_values_and_the_package_element_survive_the_trip() {
    let document = shipped(DOCUMENT);

    let driven: Vec<(&str, UIBindingKind)> = document
        .bindings
        .iter()
        .map(|binding| {
            let slot = document
                .binding_slot_of(binding)
                .expect("every binding names a slot the document declares");
            (slot.name.as_str(), slot.kind)
        })
        .collect();
    assert_eq!(
        driven,
        [
            ("status", UIBindingKind::Text),
            ("volume", UIBindingKind::Number),
            ("status", UIBindingKind::Text)
        ],
        "one attribute and the element it sits on decide what a binding carries"
    );
    assert_eq!(
        document.binding_slots.len(),
        2,
        "a name is one slot however many elements read it"
    );
    let status = document.binding_slots[0].id;
    assert_eq!(
        document.bindings_of(status).count(),
        2,
        "one authored binding drives an element in every expansion"
    );

    // The package the document needs is the one that declared the element the
    // author wrote, and the element still points at the entry that declares it.
    let [requirement] = document.packages.as_slice() else {
        panic!("the document needs the one package whose element it writes");
    };
    assert_eq!(requirement.owner, "acacia-video");
    assert_eq!(requirement.schema_version, acacia_video::VIDEO_AUTHORING_SCHEMA_VERSION);
    assert_eq!(
        requirement.runtime_extension.as_deref(),
        Some("acacia-video.ui"),
        "a mount needs the extension before the element can play"
    );
    let [element] = document.package_elements.as_slice() else {
        panic!("one element in the document comes from a package");
    };
    assert_eq!(element.package, 0);
    let clips = local_elements(&document, "clip");
    let [clip] = clips.as_slice() else {
        panic!("the projected <video> kept its identity");
    };
    assert_eq!(element.element, *clip);
    let manifest = authoring_manifest().expect("this build selected the UI package");
    let entry = manifest
        .entry(UIAuthoringEntryKind::Element, "video")
        .expect("the selected video package declares <video>");
    assert_eq!(
        element.entry,
        entry.id(),
        "the compiled element names the manifest entry it was compiled against"
    );
}

#[test]
fn an_edit_to_the_component_body_reaches_every_expansion() {
    register_video_authoring();
    let edited = insert_element(None, DOCUMENT, "reading", InsertPosition::After, NOTE)
        .expect("a label may stand beside the one it follows");

    let document = shipped(&edited);
    assert_eq!(
        texts_of(&document, "note"),
        ["note", "note"],
        "one line added to a definition is an element in every expansion of it"
    );
    assert_eq!(scopes_of(&document, "note"), [vec![0], vec![1]]);
    assert_eq!(
        children_of(&document, "frame")[0],
        ["label", "label", "input", "video"],
        "the added element stands where it was written, before the slots"
    );
}

#[test]
fn an_edit_at_a_use_site_reaches_only_the_expansion_holding_it() {
    register_video_authoring();
    let edited = set_text(None, DOCUMENT, "footer", "done").expect("a leaf label's text is writable");

    assert_eq!(
        edited,
        DOCUMENT.replace(">plain<", ">done<"),
        "the rewrite replaced one span and left the rest of the file alone"
    );
    let document = shipped(&edited);
    assert_eq!(texts_of(&document, "footer"), ["done"]);
    assert_eq!(
        texts_of(&document, "reading"),
        ["ready", "idle"],
        "content a use site owns is not shared with the other expansion"
    );
}

#[test]
fn an_edit_and_its_inverse_return_the_document_and_its_bytes() {
    register_video_authoring();
    let inserted = insert_element(None, DOCUMENT, "reading", InsertPosition::After, NOTE)
        .expect("a label may stand beside the one it follows");
    let restored = delete_element(None, &inserted, "note").expect("what was inserted can be removed");

    assert_eq!(
        restored, DOCUMENT,
        "an edit and its inverse leave the author's file byte for byte"
    );
    assert_eq!(
        shipped_bytes(&restored),
        shipped_bytes(DOCUMENT),
        "and the import ships the same document it shipped before the edit"
    );
}
