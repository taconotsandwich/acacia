//! What `Element::check_visibility` answers for each way an element can be out
//! of sight.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICollectionField, UICollectionId, UICollectionKey, UICollectionRecord};

use crate::engine::document_from_world;
use crate::test_support::systems::input_canvas;
use crate::{CheckVisibilityOptions, UIDocumentStore};

const PAGE: &str = r#"<style>
    html, body { margin: 0; }
    .none { display: none; }
    .faded { visibility: hidden; }
    .clear { opacity: 0; }
    #scroller { width: 50px; height: 20px; overflow: hidden; }
    #tall { height: 200px; }
    #cover { position: absolute; left: 0; top: 0; width: 200px; height: 200px; background-color: red; }
</style>
<div id="plain">plain</div>
<div id="none" class="none"><p id="in-none">inside</p></div>
<div id="hidden-attribute" hidden>hidden</div>
<div id="faded" class="faded"><p id="in-faded">inside</p><p id="back" style="visibility: visible">back</p></div>
<div id="clear" class="clear">clear</div>
<div id="scroller"><div id="tall"></div><p id="scrolled-out">below</p></div>
<div id="cover"></div>"#;

const ROWS: &str = r#"<!DOCTYPE html><html><head><template name="row">
<div id="cell" acacia-item-key="$key"><span acacia-bind-text="$item.label"></span></div>
</template></head><body><div id="rows" acacia-items="rows" acacia-item-template="row"></div></body></html>"#;

const SPLIT: &str = r#"<style>html, body { margin: 0; } #split { width: 206px; height: 100px; }</style>
<acacia-split-view id="split" value="0.25" open="false">
    <div id="first"><p id="in-first">one</p></div>
    <div id="second"><p id="in-second">two</p></div>
</acacia-split-view>"#;

/// The answers for element `id`: by default, and with `visibility` counted.
fn answers(world: &mut World, canvas: Entity, id: &str) -> [bool; 2] {
    let doc = document_from_world(world, canvas);
    let element = doc.get_element_by_id(id).expect("the page authors this id");
    [false, true].map(|visibility_property| element.check_visibility(CheckVisibilityOptions { visibility_property }))
}

#[test]
fn display_always_counts_and_visibility_only_when_asked() {
    let (mut world, canvas) = input_canvas(PAGE, 200, 200);
    for (id, expected) in [
        ("plain", [true, true]),
        ("none", [false, false]),
        ("in-none", [false, false]),
        ("hidden-attribute", [false, false]),
        ("faded", [true, false]),
        ("in-faded", [true, false]),
        ("back", [true, true]),
        ("clear", [true, true]),
        ("scrolled-out", [true, true]),
    ] {
        assert_eq!(answers(&mut world, canvas, id), expected, "#{id}");
    }
    assert_eq!(
        CheckVisibilityOptions::default(),
        CheckVisibilityOptions {
            visibility_property: false
        }
    );
}

#[test]
fn what_a_collapsed_split_pane_holds_is_not_visible() {
    let (mut world, canvas) = input_canvas(SPLIT, 300, 200);
    assert_eq!(answers(&mut world, canvas, "first"), [false, false]);
    assert_eq!(answers(&mut world, canvas, "in-first"), [false, false]);
    assert_eq!(answers(&mut world, canvas, "second"), [true, true]);
    assert_eq!(answers(&mut world, canvas, "in-second"), [true, true]);
}

#[test]
fn an_element_outside_the_document_is_not_visible() {
    let (mut world, canvas) = input_canvas(ROWS, 200, 200);
    let rows = UICollectionId::from_name("rows");
    let cell = {
        let doc = document_from_world(&mut world, canvas);
        let record = UICollectionRecord::new(1, vec![UICollectionField::new("label", "row")]);
        assert_eq!(doc.replace_collection(rows, &[record]), Ok(true));
        let view = doc.get_element_by_id("rows").expect("the page authors #rows");
        doc.find_collection_item(&view, &UICollectionKey::Integer(1), "cell")
            .expect("the published row holds its cell")
            .entity()
    };
    crate::systems::style::ui_style_resolution_system(&mut world);
    let options = CheckVisibilityOptions::default();
    let doc = document_from_world(&mut world, canvas);
    assert!(
        crate::Element {
            doc: &doc,
            entity: cell
        }
        .check_visibility(options)
    );
    assert_eq!(doc.replace_collection(rows, &[]), Ok(true));
    assert!(
        !crate::Element {
            doc: &doc,
            entity: cell
        }
        .check_visibility(options),
        "a row the collection took away"
    );
}

#[test]
fn an_unmounted_document_shows_nothing() {
    let (mut world, canvas) = input_canvas(PAGE, 200, 200);
    let entity = document_from_world(&mut world, canvas)
        .get_element_by_id("plain")
        .expect("the page authors #plain")
        .entity();
    world.resource_mut::<UIDocumentStore>().remove(canvas);
    let doc = document_from_world(&mut world, canvas);
    let element = crate::Element { doc: &doc, entity };
    assert!(!element.check_visibility(CheckVisibilityOptions::default()));
}

#[test]
fn a_style_write_counts_from_the_next_ui_update() {
    let (mut world, canvas) = input_canvas(PAGE, 200, 200);
    document_from_world(&mut world, canvas)
        .get_element_by_id("plain")
        .expect("the page authors #plain")
        .set_attribute("style", "display: none")
        .expect("write the style attribute");
    assert_eq!(answers(&mut world, canvas, "plain"), [true, true]);
    crate::systems::style::ui_style_resolution_system(&mut world);
    assert_eq!(answers(&mut world, canvas, "plain"), [false, false]);
}
