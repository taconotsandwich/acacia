use super::*;
use acacia_core::Vector3Int;

#[test]
fn auto_tile_3d_stroke_updates_neighbors_pick_and_undoes_in_one_step() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools::new(true);

    {
        let mut session = tools.services.session().borrow_mut();
        let mesh = dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/auto-cube.mesh",
                "bytes": BASE64.encode(acacia_mesh::encode_mesh(&acacia_mesh::primitives::cube_mesh()).unwrap()),
                "undoLabel": "Create auto mesh"
            }),
        )
        .value
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
        let material = dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/auto-material.acaciadata",
                "bytes": BASE64.encode(
                    b"type = \"acacia.material.unlitmaterial\"\n\
                      base_color = [1.0,1.0,1.0,1.0]\n\
                      alpha_mode = \"opaque\"\n"
                ),
                "undoLabel": "Create auto material"
            }),
        )
        .value
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
        let source = format!(
            r#"type = "acacia.tilemap.tileset3d"
[[auto_tile_sets]]
name = "Walls"
mode = "sides"
[auto_tile_sets.transforms]
rotate = true
prefer_untransformed = true
[[auto_tile_sets.terrains]]
name = "Wall"
color = [0.3, 0.5, 0.9, 1.0]

[[tiles]]
id = 0
name = "Solo"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [-1, -1, -1, -1, -1, -1, -1, -1]

[[tiles]]
id = 1
name = "Endcap"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [0, -1, -1, -1, -1, -1, -1, -1]
"#
        );
        let tileset = dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/auto-tiles.acaciadata",
                "bytes": BASE64.encode(source.as_bytes()),
                "undoLabel": "Create auto tileset"
            }),
        )
        .value
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
        TileTools::set(&mut session, &tools.node, "Tileset", &tileset);
    }
    tools.history("Acacia.Editor.Session.Undo.Clear");

    // Digit6 switches to AutoTile mode.
    {
        let _scope = tools.services.extension_scope();
        tools
            .services
            .extension_tool_key("Digit6", true, ToolModifiers::default());
    }
    let mut state = tools.brush(None);
    assert_eq!(state["mode"], json!(5));
    state["autoTileSet"] = json!(0);
    state["autoTileTerrain"] = json!(0);
    tools.brush(Some(state));

    // Paint (0, 0, 0) -> solo tile 0.
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.25, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 0.25, ToolPointerButton::Primary);
    assert_eq!(tools.data().get_tile(Vector3Int::ZERO).tile_id(), Some(0));

    // Paint (1, 0, 0) -> (0, 0, 0) becomes +X endcap (ori 0) and (1, 0, 0) becomes -X endcap (ori 2).
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 1.25, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 1.25, ToolPointerButton::Primary);
    let after = tools.data();
    assert_eq!(after.get_tile(Vector3Int::ZERO).tile_id(), Some(1));
    assert_eq!(after.get_tile(Vector3Int::ZERO).orientation().index(), 0);
    assert_eq!(after.get_tile(Vector3Int::new(1, 0, 0)).tile_id(), Some(1));
    assert_eq!(after.get_tile(Vector3Int::new(1, 0, 0)).orientation().index(), 2);

    // Pick on (1, 0, 0) populates autoTileSet and autoTileTerrain.
    let mut pick_state = tools.brush(None);
    pick_state["mode"] = json!(2);
    pick_state["autoTileSet"] = json!(-1);
    pick_state["autoTileTerrain"] = json!(-1);
    tools.brush(Some(pick_state));
    tools.pointer(ToolPointerPhase::Down, 1.25, ToolPointerButton::Primary);
    let picked = tools.brush(None);
    assert_eq!(picked["autoTileSet"], json!(0));
    assert_eq!(picked["autoTileTerrain"], json!(0));

    // One undo reverts BOTH (1, 0, 0) AND its neighbor (0, 0, 0) back to tile 0!
    tools.history("Acacia.Editor.Session.Undo.Undo");
    let undone = tools.data();
    assert_eq!(undone.get_tile(Vector3Int::ZERO).tile_id(), Some(0));
    assert!(undone.get_tile(Vector3Int::new(1, 0, 0)).is_empty());

    // Redo, then right-drag erase (1, 0, 0) in AutoTile mode -> (0, 0, 0) reverts to solo tile 0.
    tools.history("Acacia.Editor.Session.Undo.Redo");
    let mut erase_state = tools.brush(None);
    erase_state["mode"] = json!(5);
    tools.brush(Some(erase_state));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 1.25, ToolPointerButton::Secondary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 1.25, ToolPointerButton::Secondary);
    let erased = tools.data();
    assert_eq!(erased.get_tile(Vector3Int::ZERO).tile_id(), Some(0));
    assert!(erased.get_tile(Vector3Int::new(1, 0, 0)).is_empty());
}
