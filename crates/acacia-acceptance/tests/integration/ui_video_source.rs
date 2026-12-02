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

use acacia_ui_api::UiAuthoringEntryKind;
use acacia_ui_compiler::{CompiledBindingKind, CompiledUiDocument, compile_ui_document};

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
    const MARKUP: &str = r#"<html>
  <head>
    <style>
      #panel { width: 240px; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="panel" id="panel" class="root">
      <label data-acacia-id="title">Title</label>
      <button data-acacia-id="start" class="primary">Start</button>
    </panel>
  </body>
</html>
"#;
    let (edited, inserted_id) = insert_ui_element_template(None, MARKUP, "panel", "video").unwrap();

    assert_eq!(inserted_id, "video");
    // The runtime `<video>` element tag and its authoring class/CSS.
    assert!(edited.contains("data-acacia-id=\"video\""));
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
    <ui-component name="meter">
      <ui-param name="caption" default="idle"></ui-param>
      <panel data-acacia-id="frame" class="meter">
        <label data-acacia-id="reading" data-bind-text="status">$caption</label>
        <slot name="readout"></slot>
        <slot></slot>
      </panel>
    </ui-component>
    <panel data-acacia-id="hud" id="hud">
      <ui-use component="meter" caption="ready">
        <ui-fill slot="readout">
          <input type="range" data-acacia-id="level" data-bind-value="volume">
        </ui-fill>
        <video data-acacia-id="clip" playback-speed="1.5"></video>
      </ui-use>
      <ui-use component="meter">
        <label data-acacia-id="footer">plain</label>
      </ui-use>
    </panel>
  </body>
</html>
"#;

/// A line an author adds to the component's body. What the editor inserts is
/// markup, so the fixture states it the way the author would have typed it.
const NOTE: &str = r#"<label data-acacia-id="note">note</label>"#;

/// The bytes an import would ship for `markup`.
///
/// Nothing here shortcuts the trip: the manifest is the editor's own, which is
/// the importer's assembly, and the compile is the one the import performs.
fn shipped_bytes(markup: &str) -> Vec<u8> {
    register_video_authoring();
    let manifest = authoring_manifest().expect("this build selected the UI package");
    compile_ui_document(DOCUMENT_PATH, markup, &manifest)
        .expect("the authored document compiles")
        .to_bytes()
}

/// The document a runtime loads for `markup`: the import's bytes, read back.
fn shipped(markup: &str) -> CompiledUiDocument {
    CompiledUiDocument::from_bytes(&shipped_bytes(markup)).expect("the bytes an import wrote are a document")
}

/// The text each element named `name` carries, one entry per expansion that
/// copied it, in document order. The lookup is the writable text slot, so an
/// empty answer means the element has no text to write rather than no slot.
fn texts_of<'a>(document: &'a CompiledUiDocument, name: &str) -> Vec<&'a str> {
    document
        .local_ids()
        .iter()
        .filter(|local| document.string(local.name) == name)
        .map(|local| {
            document
                .text_slot(local.element)
                .and_then(|slot| slot.text)
                .and_then(|text| document.text(text))
                .unwrap_or_default()
        })
        .collect()
}

/// The expansion each element named `name` stands in, as the instance indices
/// on its path, in document order. An identity written inside a component body
/// answers once per expansion, and the path is what tells those answers apart.
fn scopes_of(document: &CompiledUiDocument, name: &str) -> Vec<Vec<u32>> {
    document
        .local_ids()
        .iter()
        .filter(|local| document.string(local.name) == name)
        .map(|local| {
            document
                .instance_path(local.element)
                .iter()
                .map(|instance| instance.index())
                .collect()
        })
        .collect()
}

/// The tags of the element children of each element named `name`, in document
/// order. This is what a slot projected: the content a use site wrote, standing
/// where the definition put the slot.
fn children_of<'a>(document: &'a CompiledUiDocument, name: &str) -> Vec<Vec<&'a str>> {
    document
        .local_ids()
        .iter()
        .filter(|local| document.string(local.name) == name)
        .map(|local| {
            document
                .element(local.element)
                .expect("an identity names an element")
                .children
                .iter()
                .filter_map(|child| document.element(*child))
                .map(|child| document.string(child.tag))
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
        [Vec::<u32>::new()],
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

    let driven: Vec<(&str, CompiledBindingKind)> = document
        .bindings()
        .iter()
        .map(|binding| {
            let slot = document
                .binding_slot_of(binding)
                .expect("every binding names a slot the document declares");
            (document.string(slot.name), slot.kind)
        })
        .collect();
    assert_eq!(
        driven,
        [
            ("status", CompiledBindingKind::Text),
            ("volume", CompiledBindingKind::Number),
            ("status", CompiledBindingKind::Text)
        ],
        "one attribute and the element it sits on decide what a binding carries"
    );
    assert_eq!(
        document.binding_slots().len(),
        2,
        "a name is one slot however many elements read it"
    );
    let status = document.binding_slots()[0].id;
    assert_eq!(
        document.bindings_of(status).count(),
        2,
        "one authored binding drives an element in every expansion"
    );

    // The package the document needs is the one that declared the element the
    // author wrote, and the element still points at the entry that declares it.
    let [requirement] = document.packages() else {
        panic!("the document needs the one package whose element it writes");
    };
    assert_eq!(document.string(requirement.owner), "acacia-video");
    assert_eq!(requirement.schema_version, 1);
    assert_eq!(
        requirement.runtime_extension.map(|id| document.string(id)),
        Some("acacia-video.ui"),
        "a mount needs the extension before the element can play"
    );
    let [element] = document.package_elements() else {
        panic!("one element in the document comes from a package");
    };
    assert_eq!(element.package, 0);
    let clip = document
        .local_ids()
        .iter()
        .find(|local| document.string(local.name) == "clip")
        .expect("the projected <video> kept its identity");
    assert_eq!(element.element, clip.element);
    let manifest = authoring_manifest().expect("this build selected the UI package");
    let entry = manifest
        .entry(UiAuthoringEntryKind::Element, "video")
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
