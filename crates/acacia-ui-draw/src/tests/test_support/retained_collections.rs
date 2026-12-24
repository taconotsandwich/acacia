use super::*;
use acacia_ui_api::UICollectionId;
use acacia_ui_mount::test_support::take;
use acacia_ui_mount::{UICollectionChange, UICollectionRecord, UISelectionKey};

pub const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
#hierarchy, #inspector { position:absolute; left:0; width:100px; height:24px; }
#hierarchy { top:0; } #inspector { top:24px; }
#chart { position:absolute; left:120px; top:0; display:flex; width:600px; height:80px; }
.bar { flex-shrink:0; width:1px; height:20px; background-color:blue; }
.bar:hover { background-color:red; }
.bar:nth-child(even) { border-top-width:1px; }
.bar + .bar { color:green; }
</style><template name="bar"><div id="bar" class="bar" acacia-item-key="$key"></div></template></head><body>
<div id="hierarchy"><span>Hierarchy</span></div>
<div id="inspector"><span>Inspector</span></div>
<div id="chart" acacia-items="frames" acacia-item-template="bar"></div>
</body></html>"#;

pub fn collection() -> UICollectionId {
    UICollectionId::from_name("frames")
}

pub fn record(value: i64) -> UICollectionRecord {
    UICollectionRecord::new(key(value), vec![])
}

pub fn state_mut(world: &mut World, entity: acacia_core::Entity) -> &mut MountedUIInstance {
    world
        .resource_mut::<UIDocumentStore>()
        .into_inner()
        .get_mut(entity)
        .unwrap()
}

pub fn settle(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

pub fn fixture(count: i64) -> (World, acacia_core::Entity) {
    fixture_with(MARKUP, count)
}

pub fn fixture_with(markup: &str, count: i64) -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(markup, 800, 200);
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    with_canvas_mut(&mut world, entity, |world, state| {
        acacia_ui_mount::replace_presentation_collection(world, state, collection(), (0..count).map(record).collect())
            .unwrap();
    });
    settle(&mut world);
    take();
    (world, entity)
}

pub fn replace_oldest(world: &mut World, entity: acacia_core::Entity, oldest: i64, count: i64) {
    with_canvas_mut(world, entity, |world, state| {
        acacia_ui_mount::apply_presentation_collection_diff(
            world,
            state,
            collection(),
            &[
                UICollectionChange::Remove { key: key(oldest) },
                UICollectionChange::Insert {
                    after: Some(key(oldest + count - 1)),
                    record: record(oldest + count),
                },
            ],
        )
        .unwrap();
    });
}

pub fn item(world: &World, state: &MountedUIInstance, value: i64) -> acacia_core::Entity {
    state
        .collection_item_handle(world, state.element_handle(world, "chart").unwrap(), &key(value), "bar")
        .unwrap()
}

pub(crate) fn key(value: i64) -> UISelectionKey {
    UISelectionKey::Integer(value)
}
