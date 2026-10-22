use super::*;
use crate::test_support::take_counters;
use acacia_ui_layout::DirtyFlags;
use std::collections::BTreeMap;

const MARKUP: &str = r#"<html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
.row { height:20px; }
.row + .row { color:green; }
.row:hover { color:red; }
</style></head><body>
<div class="row">One</div><div class="row">Two</div><div class="row">Three</div>
</body></html>"#;

fn settle(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}

fn restyle_all(world: &mut World, entity: acacia_core::Entity) {
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .mark_all_dirty(DirtyFlags::STYLE_DIRTY);
    settle(world);
}

fn fixture() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(MARKUP, 400, 200);
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    settle(&mut world);
    take_counters();
    (world, entity)
}

#[test]
fn work_counters_count_each_restyled_node_and_its_selector_matches() {
    let (mut world, entity) = fixture();
    let nodes = canvas(&world, entity).node_count() as u64;

    restyle_all(&mut world, entity);
    let once = take_counters();
    assert_eq!(once.get("ui.style"), Some(&nodes), "{once:?}");
    let matches = once.get("style.match_attempts").copied().unwrap_or(0);
    assert!(matches > 0, "a restyle matches selectors: {once:?}");

    restyle_all(&mut world, entity);
    restyle_all(&mut world, entity);
    let twice = take_counters();
    assert_eq!(
        (twice.get("ui.style"), twice.get("style.match_attempts")),
        (Some(&(2 * nodes)), Some(&(2 * matches))),
        "an extra style pass is counted as exactly one more: {twice:?}"
    );
}

#[test]
fn work_counters_are_empty_for_a_settled_document() {
    let (mut world, _) = fixture();
    settle(&mut world);
    assert_eq!(take_counters(), BTreeMap::new());
}
