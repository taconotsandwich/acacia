use crate::{MountedUIInstance, UICollectionRecord, UISelectionKey};
use acacia_ui_api::UICollectionId;

pub const MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
acacia-tree-view { width: 200px; height: 100px; }
</style><template name="row">
  <div id="row" acacia-item-key="$key" acacia-bind-text="$key" style="height: 20px"></div>
</template>
</head><body><acacia-tree-view id="tree" aria-multiselectable="true" acacia-overscan="1"
acacia-items="rows" acacia-item-template="row"></acacia-tree-view>
<acacia-tree-view id="other" acacia-items="rows"
acacia-item-template="row"></acacia-tree-view></body></html>"#;

pub fn key(value: i64) -> UISelectionKey {
    UISelectionKey::Integer(value)
}
pub fn record(value: i64, parent: Option<i64>) -> UICollectionRecord {
    let mut record = UICollectionRecord::new(key(value), vec![]);
    record.parent = parent.map(key);
    record
}
pub fn collection() -> UICollectionId {
    UICollectionId::from_name("rows")
}
pub fn fill(world: &mut acacia_ecs::World, state: &mut MountedUIInstance) {
    crate::replace_presentation_collection(
        world,
        state,
        collection(),
        vec![
            record(1, None),
            record(2, Some(1)),
            record(3, Some(2)),
            record(4, None),
            UICollectionRecord::new(UISelectionKey::Text("1".into()), vec![]),
        ],
    )
    .unwrap();
}
pub fn projected(state: &MountedUIInstance, view: usize) -> Vec<UISelectionKey> {
    state
        .collections
        .projection(view)
        .unwrap()
        .mounted
        .iter()
        .map(|(key, _)| key.clone())
        .collect()
}
