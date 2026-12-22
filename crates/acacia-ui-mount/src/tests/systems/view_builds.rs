use super::*;
use crate::test_support::systems::with_canvas_mut;
use crate::test_support::take_view_builds;
use acacia_text::FontSystem;
use acacia_ui_layout::DirtyFlags;

/// Two document sizes, in units of [`document`]. Both overflow the canvas, so
/// a frame runs the same passes for either.
const FEW: usize = 4;
const MANY: usize = 12;

/// A document with `units` of each kind of box the frame's passes treat on
/// their own: inline text, controls, a table, a popup, a disclosure and
/// generated content.
fn document(units: usize) -> (World, acacia_core::Entity) {
    let body: String = (0..units)
        .map(|unit| {
            format!(
                r#"<div><span>Label {unit}</span> <b>bold</b> text <button>Go</button></div>
<div><input type="text" value="field"><select><option>One</option><option>Two</option></select></div>
<table><tr><td>A</td><td>B</td></tr></table>
<div popover id="pop{unit}">Popup</div>
<details open><summary>More</summary><p>Body</p></details>
<div class="mark">Generated</div>"#
            )
        })
        .collect();
    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
.mark::before {{ content:"*"; display:block; }}
</style></head><body>{body}</body></html>"#
    );
    let (mut world, entity) = input_canvas(&markup, 800, 600);
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    for _ in 0..3 {
        frame(&mut world);
    }
    (world, entity)
}

fn frame(world: &mut World) {
    crate::systems::popup::ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    crate::systems::popup::ui_popup_placement_system(world);
    ui_text_shaping_system(world);
    crate::systems::semantics::ui_semantics_system(world);
}

/// The views one frame opens after every node was marked with `dirty`, and how
/// many nodes there are.
fn builds(units: usize, dirty: DirtyFlags) -> (usize, usize) {
    let (mut world, entity) = document(units);
    with_canvas_mut(&mut world, entity, |world, state| state.mark_all_dirty(world, dirty));
    take_view_builds();
    frame(&mut world);
    (take_view_builds(), canvas(&world, entity).node_count(&world))
}

#[test]
fn an_idle_frame_opens_as_many_views_for_many_nodes_as_for_few() {
    let (few, _) = builds(FEW, DirtyFlags::empty());
    let (many, _) = builds(MANY, DirtyFlags::empty());
    assert!(few > 0, "the frame reads the document");
    assert_eq!(few, many);
}

#[test]
fn a_layout_pass_opens_as_many_views_for_many_nodes_as_for_few() {
    let (idle, _) = builds(FEW, DirtyFlags::empty());
    let (few, _) = builds(FEW, DirtyFlags::LAYOUT_DIRTY);
    let (many, _) = builds(MANY, DirtyFlags::LAYOUT_DIRTY);
    assert!(few > idle, "the frame lays the document out");
    assert_eq!(few, many);
}

#[test]
fn a_restyle_opens_views_before_and_after_each_nodes_new_style() {
    let (few, few_nodes) = builds(FEW, DirtyFlags::STYLE_DIRTY);
    let (many, many_nodes) = builds(MANY, DirtyFlags::STYLE_DIRTY);
    assert_eq!(many - few, 2 * (many_nodes - few_nodes));
}
