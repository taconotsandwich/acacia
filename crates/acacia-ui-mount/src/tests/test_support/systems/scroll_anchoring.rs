// -----------------------------------------------------------------------
// Scroll anchoring.
//
// A box that has scrolled keeps showing what it was showing when the layout
// under it changes: the offset is whatever puts the content the viewer was
// reading back where it was. These cover which content is held still, which
// is not, and which boxes take part at all.
// -----------------------------------------------------------------------

/// A 100x50 box scrolling a column of 20px rows under one box whose height a
/// test changes to move everything below it.
pub const ANCHOR_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#viewport { width: 100px; height: 50px; overflow: scroll; }
#grower { width: 100px; height: 20px; }
.row { width: 100px; height: 20px; }
</style></head><body><div id="viewport"><div id="grower"></div><div class="row" id="r0"></div><div class="row" id="r1"></div><div class="row" id="r2"></div><div class="row" id="r3"></div></div></body></html>"#;

/// Write one longhand on an authored id and lay the document out again, which
/// is the relayout an anchor has to survive.
pub fn restyle(
    world: &mut World,
    entity: acacia_core::Entity,
    authored_id: &str,
    property: &str,
    value: &crate::UiPropertyValue,
) {
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let node = state
            .find_authored_node(authored_id)
            .expect("the test document authors this id");
        set_inline_style_property(state, node, property, value);
    }
    ui_style_resolution_system(world);
    ui_layout_system(world);
}
