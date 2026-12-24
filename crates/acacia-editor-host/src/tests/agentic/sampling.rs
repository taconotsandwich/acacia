use super::*;
use acacia_editor::state::{AssetEntry, ConsoleEntry, PublishedSnapshot};
use std::sync::Arc;

/// A board that looks at a state each time it is published.
struct Looks {
    board: Board,
    state: EditorState,
    version: u64,
}

impl Looks {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let mut state = EditorState::default();
        state.new_world("assets/worlds/main.acacia");
        let mut looks = Self {
            board: Board::default(),
            state,
            version: 0,
        };
        looks.look();
        looks
    }

    /// Publish the state, and answer the world and asset revisions the board
    /// is at after it looked.
    fn look(&mut self) -> (u64, u64) {
        self.version += 1;
        let published = PublishedSnapshot {
            version: self.version,
            snapshot: Arc::new(self.state.snapshot()),
        };
        let world = self.board.sample(&published);
        let status = self.board.status(&published.snapshot);
        assert_eq!(status["worldRevision"], world);
        (world, status["assetsRevision"].as_u64().unwrap())
    }

    fn assets(names: &[&str]) -> Vec<AssetEntry> {
        names
            .iter()
            .map(|name| AssetEntry::new(*name, *name, "Texture", format!("assets/{name}.png")))
            .collect()
    }
}

#[test]
fn a_changed_node_raises_the_world_revision_alone() {
    let mut looks = Looks::new();
    let (world, assets) = looks.look();

    looks.state.create_node();
    assert_eq!(looks.look(), (world + 1, assets), "a new node");

    let node = looks.state.snapshot().selected_node_id;
    looks.state.rename_node(&node, "Renamed").unwrap();
    assert_eq!(looks.look(), (world + 2, assets), "a changed node");
}

#[test]
fn a_changed_asset_raises_the_asset_revision_alone() {
    let mut looks = Looks::new();
    let (world, assets) = looks.look();

    looks.state.set_assets(Looks::assets(&["crate"]));
    assert_eq!(looks.look(), (world, assets + 1), "a new asset");

    looks.state.set_assets(Looks::assets(&["barrel"]));
    assert_eq!(looks.look(), (world, assets + 2), "a changed asset");
}

#[test]
fn a_publish_with_the_nodes_and_assets_it_had_raises_neither_revision() {
    let mut looks = Looks::new();
    looks.state.create_node();
    looks.state.set_assets(Looks::assets(&["crate"]));
    let node = looks.state.snapshot().selected_node_id;
    let told = looks.look();

    looks.state.push_console_entry(ConsoleEntry::info("logged", "test"));
    assert_eq!(looks.look(), told, "a log line");

    looks.state.set_assets(Looks::assets(&["crate"]));
    assert_eq!(looks.look(), told, "a refresh that read the same assets");

    let name = looks.state.snapshot().selected_node_name;
    looks.state.rename_node(&node, "Renamed").unwrap();
    looks.state.rename_node(&node, &name).unwrap();
    assert_eq!(looks.look(), told, "a rename taken back by hand before the look");
}
