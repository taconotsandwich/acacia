use super::*;
use crate::test_support::take_counters;
use acacia_ui_layout::DirtyFlags;

pub const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
.row { height:20px; }
.row + .row { color:green; }
.row:hover { color:red; }
</style></head><body>
<div class="row">One</div><div class="row">Two</div><div class="row">Three</div>
</body></html>"#;

pub fn settle(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}

pub fn restyle_all(world: &mut World, entity: acacia_core::Entity) {
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .mark_all_dirty(DirtyFlags::STYLE_DIRTY);
    settle(world);
}

pub fn fixture() -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(MARKUP, 400, 200);
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    settle(&mut world);
    take_counters();
    (world, entity)
}
