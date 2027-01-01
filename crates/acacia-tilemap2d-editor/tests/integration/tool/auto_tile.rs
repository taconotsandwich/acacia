use super::*;

fn wang_tileset_png_bytes() -> Vec<u8> {
    let mut image = image::RgbaImage::new(128, 32);
    for (x, _, pixel) in image.enumerate_pixels_mut() {
        let tile = (x / 32) as u8;
        *pixel = image::Rgba([40 + tile * 50, 140, 80, 255]);
    }
    let mut buffer = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

/// Tiled edge Wang set with 4 tiles on a 4x1 32x32 sheet:
/// - 0: isolated dead-end (N=1)
/// - 1: E+W straight (E=1, W=1)
/// - 2: E dead-end (E=1)
/// - 3: W dead-end (W=1)
const WANG_TSX: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<tileset version="1.10" tiledversion="1.10.2" name="roads" tilewidth="32" tileheight="32" tilecount="4" columns="4">
  <image source="roads.png" width="128" height="32"/>
  <wangsets>
    <wangset name="Roads" type="edge" tile="-1">
      <wangcolor name="Road" color="#d9a066" tile="-1" probability="1"/>
      <wangtile tileid="0" wangid="1,0,0,0,0,0,0,0"/>
      <wangtile tileid="1" wangid="0,0,1,0,0,0,1,0"/>
      <wangtile tileid="2" wangid="0,0,1,0,0,0,0,0"/>
      <wangtile tileid="3" wangid="0,0,0,0,0,0,1,0"/>
    </wangset>
  </wangsets>
</tileset>
"##;

#[test]
fn auto_tile_2d_stroke_updates_neighbors_pick_and_undoes_in_one_step() {
    crate::initialize_editor_registry();
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let tools = TileTools2D::new(true);

    {
        let mut session = tools.services.session().borrow_mut();
        dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/roads.png",
                "bytes": BASE64.encode(wang_tileset_png_bytes()),
                "undoLabel": "Create roads image"
            }),
        );
        std::fs::write(tools.project.join("assets/roads.tsx"), WANG_TSX).unwrap();
        dispatch(
            &mut session,
            "Acacia.Editor.Session.Assets.WriteBytes",
            json!({
                "path": "assets/roads.tilesetimport",
                "bytes": BASE64.encode(b"[tileset]\nmode = \"tiled_json\"\nsource = \"roads.tsx\"\n"),
                "undoLabel": "Create roads tileset"
            }),
        );
        let tileset_id = session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.kind == "acacia.tilemap.tileset" && asset.path.contains("roads"))
            .expect("Tiled Wang tileset must publish acacia.tilemap.tileset")
            .id
            .clone();
        TileTools2D::set_field(
            &mut session,
            &tools.node,
            "Tileset",
            json!({"kind": "Value", "value": {"asset": tileset_id}}),
        );
    }
    tools.history("Acacia.Editor.Session.Undo.Clear");

    // Switch to AutoTile mode via Digit6 and select set 0, terrain 0.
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

    // Paint cell (0, 0), then drag-paint (1, 0) and (2, 0) in one stroke:
    // (0, 0) starts as a dead-end (0, 2, or 3), then re-solves to East endcap (tile 2),
    // (1, 0) becomes E+W (tile 1), and (2, 0) becomes West endcap (tile 3).
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.10, 0.10, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 0.10, 0.10, ToolPointerButton::Primary);
    let solo_tile = tools.data().get_tile(Vector2Int::new(0, 0)).tile_id();
    assert!(
        matches!(solo_tile, Some(0 | 2 | 3)),
        "expected a dead-end tile, got {solo_tile:?}"
    );

    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.42, 0.10, ToolPointerButton::Primary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Drag, 0.74, 0.10, ToolPointerButton::Primary);
    tools.pointer(ToolPointerPhase::Up, 0.74, 0.10, ToolPointerButton::Primary);

    let after_stroke = tools.data();
    assert_eq!(after_stroke.get_tile(Vector2Int::new(0, 0)).tile_id(), Some(2));
    assert_eq!(after_stroke.get_tile(Vector2Int::new(1, 0)).tile_id(), Some(1));
    assert_eq!(after_stroke.get_tile(Vector2Int::new(2, 0)).tile_id(), Some(3));

    // Pick on (1, 0) restores autoTileSet = 0 and autoTileTerrain = 0.
    let mut pick_state = tools.brush(None);
    pick_state["mode"] = json!(2);
    pick_state["autoTileSet"] = json!(-1);
    pick_state["autoTileTerrain"] = json!(-1);
    tools.brush(Some(pick_state));
    tools.pointer(ToolPointerPhase::Down, 0.42, 0.10, ToolPointerButton::Primary);
    let picked = tools.brush(None);
    assert_eq!(picked["autoTileSet"], json!(0));
    assert_eq!(picked["autoTileTerrain"], json!(0));

    // One undo reverts BOTH the painted cells (1, 0), (2, 0) AND the changed neighbor (0, 0)!
    tools.history("Acacia.Editor.Session.Undo.Undo");
    let undone = tools.data();
    assert_eq!(undone.get_tile(Vector2Int::new(0, 0)).tile_id(), solo_tile);
    assert!(undone.get_tile(Vector2Int::new(1, 0)).is_empty());
    assert!(undone.get_tile(Vector2Int::new(2, 0)).is_empty());

    // Redo, then right-drag erase (1, 0) in AutoTile mode -> neighbors update, one undo restores.
    tools.history("Acacia.Editor.Session.Undo.Redo");
    let mut erase_state = tools.brush(None);
    erase_state["mode"] = json!(5);
    tools.brush(Some(erase_state));
    assert_eq!(
        tools.pointer(ToolPointerPhase::Down, 0.42, 0.10, ToolPointerButton::Secondary),
        ToolResponse::Captured
    );
    tools.pointer(ToolPointerPhase::Up, 0.42, 0.10, ToolPointerButton::Secondary);
    let after_erase = tools.data();
    assert!(after_erase.get_tile(Vector2Int::new(1, 0)).is_empty());
    assert!(matches!(
        after_erase.get_tile(Vector2Int::new(0, 0)).tile_id(),
        Some(0 | 2 | 3)
    ));
    assert!(matches!(
        after_erase.get_tile(Vector2Int::new(2, 0)).tile_id(),
        Some(0 | 2 | 3)
    ));

    tools.history("Acacia.Editor.Session.Undo.Undo");
    assert_eq!(tools.data().get_tile(Vector2Int::new(1, 0)).tile_id(), Some(1));
}
