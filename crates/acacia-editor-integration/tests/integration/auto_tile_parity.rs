//! End-to-end Rust vs C# auto-tile parity test for both `Tilemap2D` and
//! `Tilemap3D` through the real CoreCLR runtime, `NativeMethods.g.cs`, and
//! `acacia-tilemap{2d,3d}-ffi`, compared cell-for-cell against the Rust
//! runtime solver (`TileData.Query` `autoTileSet` / `autoTileErase`).

use std::io::Cursor;

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor::state::NodeDimension;
use acacia_editor_play::{PlayModeBackend, PlaySessionStart, PlayViewport};
use acacia_editor_protocol::{EditorHostRequest, routes::api};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};

const SCRIPT_2D: &str = r#"
using System;
using System.Globalization;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap2D;

public sealed partial class AutoTile2DParity : AcaciaScript2D, IUpdate
{
    public string Status = "";
    public string MidCells = "";
    public string FinalCells = "";
    private int _stage = 0;

    private static string Dump(Tilemap2D map)
    {
        string result = "";
        for (int x = 0; x < 3; x++)
        {
            if (x > 0) result += ";";
            TileCell2D cell = map.GetTile(new Vector2Int(x, 0));
            int flips =
                (cell.FlipHorizontal ? 1 : 0)
                | (cell.FlipVertical ? 2 : 0)
                | (cell.FlipDiagonal ? 4 : 0);
            result += string.Format(
                CultureInfo.InvariantCulture,
                "{0}:{1}:{2}",
                cell.TileId,
                flips,
                cell.Tint
            );
        }
        return result;
    }

    public void Update()
    {
        try
        {
            Tilemap2D map = Tilemap2D.Of(Entity);
            if (_stage == 0)
            {
                try
                {
                    map.EraseAutoTiles(ReadOnlySpan<Vector2Int>.Empty, 0);
                }
                catch (InvalidOperationException ex) when (ex.Message.Contains("NotReady"))
                {
                    return;
                }
                map.AutoTileSeed = 42UL;
                if (map.AutoTileSeed != 42UL)
                    throw new InvalidOperationException("seed mismatch");

                bool caughtSet = false;
                try { map.SetAutoTile(Vector2Int.Zero, 9, 0); }
                catch (ArgumentOutOfRangeException ex) when (ex.ParamName == "set") { caughtSet = true; }
                if (!caughtSet) throw new InvalidOperationException("missing set error");

                bool caughtTerrain = false;
                try { map.SetAutoTile(Vector2Int.Zero, 0, 9); }
                catch (ArgumentOutOfRangeException ex) when (ex.ParamName == "terrain") { caughtTerrain = true; }
                if (!caughtTerrain) throw new InvalidOperationException("missing terrain error");

                bool caughtNoTile = false;
                try { map.SetAutoTile(Vector2Int.Zero, 0, 1); }
                catch (InvalidOperationException) { caughtNoTile = true; }
                if (!caughtNoTile) throw new InvalidOperationException("missing NoTile error");

                bool caughtOverflow = false;
                try { map.SetAutoTiles([Vector2Int.Zero, new Vector2Int(int.MaxValue, 0)], 0, 0); }
                catch (InvalidOperationException) { caughtOverflow = true; }
                if (!caughtOverflow) throw new InvalidOperationException("missing overflow error");
                if (map.GetTile(Vector2Int.Zero).TileId != -1)
                    throw new InvalidOperationException("failed batch mutated cell");

                map.SetAutoTile(new Vector2Int(0, 0), 0, 0);
                map.SetAutoTiles([new Vector2Int(2, 0), new Vector2Int(1, 0)], 0, 0);
                MidCells = Dump(map);
                map.EraseAutoTile(new Vector2Int(1, 0), 0);
                _stage = 1;
            }
            else if (_stage == 1)
            {
                FinalCells = Dump(map);
                Status = "ok";
                _stage = 2;
            }
        }
        catch (Exception ex)
        {
            Status = ex.GetType().Name + ": " + ex.Message;
            _stage = 2;
        }
    }
}
"#;

const SCRIPT_3D: &str = r#"
using System;
using System.Globalization;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tilemap3D;

public sealed partial class AutoTile3DParity : AcaciaScript3D, IUpdate
{
    public string Status = "";
    public string MidCells = "";
    public string FinalCells = "";
    private int _stage = 0;

    private static string Dump(Tilemap3D map)
    {
        Vector3Int[] coords = [
            new Vector3Int(0, 0, 0),
            new Vector3Int(0, 1, 0),
            new Vector3Int(1, 0, 0),
            new Vector3Int(2, 0, 0),
        ];
        string result = "";
        for (int i = 0; i < coords.Length; i++)
        {
            if (i > 0) result += ";";
            TileCell3D cell = map.GetTile(coords[i]);
            result += string.Format(
                CultureInfo.InvariantCulture,
                "{0}:{1}",
                cell.TileId,
                cell.Orientation.Index
            );
        }
        return result;
    }

    public void Update()
    {
        try
        {
            Tilemap3D map = Tilemap3D.Of(Entity);
            if (_stage == 0)
            {
                try
                {
                    map.EraseAutoTiles(ReadOnlySpan<Vector3Int>.Empty, 0);
                }
                catch (InvalidOperationException ex) when (ex.Message.Contains("NotReady"))
                {
                    return;
                }
                map.AutoTileSeed = 99UL;
                if (map.AutoTileSeed != 99UL)
                    throw new InvalidOperationException("seed mismatch");

                bool caughtSet = false;
                try { map.SetAutoTile(Vector3Int.Zero, 9, 0); }
                catch (ArgumentOutOfRangeException ex) when (ex.ParamName == "set") { caughtSet = true; }
                if (!caughtSet) throw new InvalidOperationException("missing set error");

                bool caughtTerrain = false;
                try { map.SetAutoTile(Vector3Int.Zero, 0, 9); }
                catch (ArgumentOutOfRangeException ex) when (ex.ParamName == "terrain") { caughtTerrain = true; }
                if (!caughtTerrain) throw new InvalidOperationException("missing terrain error");

                bool caughtNoTile = false;
                try { map.SetAutoTile(Vector3Int.Zero, 0, 2); }
                catch (InvalidOperationException) { caughtNoTile = true; }
                if (!caughtNoTile) throw new InvalidOperationException("missing NoTile error");

                bool caughtOverflow = false;
                try { map.SetAutoTiles([Vector3Int.Zero, new Vector3Int(int.MaxValue, 0, 0)], 0, 0); }
                catch (InvalidOperationException) { caughtOverflow = true; }
                if (!caughtOverflow) throw new InvalidOperationException("missing overflow error");
                if (map.GetTile(Vector3Int.Zero).TileId != -1)
                    throw new InvalidOperationException("failed batch mutated cell");

                map.SetAutoTile(new Vector3Int(0, 0, 0), 0, 1);
                map.SetAutoTile(new Vector3Int(0, 1, 0), 0, 0);
                map.SetAutoTiles([new Vector3Int(2, 0, 0), new Vector3Int(1, 0, 0)], 0, 0);
                MidCells = Dump(map);
                map.EraseAutoTile(new Vector3Int(0, 1, 0), 0);
                _stage = 1;
            }
            else if (_stage == 1)
            {
                FinalCells = Dump(map);
                Status = "ok";
                _stage = 2;
            }
        }
        catch (Exception ex)
        {
            Status = ex.GetType().Name + ": " + ex.Message;
            _stage = 2;
        }
    }
}
"#;

const ROADS_TSX: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<tileset version="1.10" tiledversion="1.10.2" name="roads" tilewidth="32" tileheight="32" tilecount="4" columns="4">
  <image source="roads.png" width="128" height="32"/>
  <wangsets>
    <wangset name="Roads" type="edge" tile="-1">
      <wangcolor name="Road" color="#d9a066" tile="-1" probability="1"/>
      <wangcolor name="Missing" color="#ff0000" tile="-1" probability="1"/>
      <wangtile tileid="0" wangid="1,0,0,0,0,0,0,0"/>
      <wangtile tileid="1" wangid="0,0,1,0,0,0,1,0"/>
      <wangtile tileid="2" wangid="0,0,1,0,0,0,0,0"/>
      <wangtile tileid="3" wangid="0,0,0,0,0,0,1,0"/>
    </wangset>
  </wangsets>
</tileset>
"##;

fn png_128x32() -> Vec<u8> {
    let mut image = image::RgbaImage::new(128, 32);
    for (x, _, pixel) in image.enumerate_pixels_mut() {
        *pixel = image::Rgba([40 + ((x / 32) as u8) * 50, 140, 80, 255]);
    }
    let mut buffer = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

fn dispatch(session: &mut EditorSession, api_name: &str, args: Value) -> Value {
    let req: EditorHostRequest = serde_json::from_value(json!({ "api": api_name, "arguments": args })).unwrap();
    let resp = EditorHost::new().dispatch(session, req);
    assert!(resp.is_success(), "{api_name}: {resp:?}");
    serde_json::to_value(resp.value.unwrap_or(acacia_editor_protocol::EditorHostValue::Null)).unwrap()
}

fn query_tile_data(session: &mut EditorSession, dimension: &str, payload: Value) -> Value {
    let raw = dispatch(
        session,
        acacia_tilemap_editor::routes::api::EDITOR_SESSION_TILE_DATA_QUERY,
        json!({ "dimension": dimension, "request": payload.to_string() }),
    );
    serde_json::from_str(raw.as_str().unwrap()).unwrap()
}

fn script_str(world: &NodeFile, node_name: &str, script_name: &str, field: &str) -> String {
    world
        .nodes
        .iter()
        .find(|n| n.name.as_ref() == node_name)
        .and_then(|n| n.scripts.get(script_name))
        .and_then(|s| s.get(field))
        .and_then(acacia_binary::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[test]
fn csharp_and_rust_auto_tile_apis_produce_identical_2d_and_3d_maps() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project, Some("sample-core".into())).unwrap();
    dispatch(
        &mut session,
        api::PROJECT_ENGINE_PACKAGES_SET_ENABLED,
        json!({ "enabled": ["acacia-script-cs", "acacia-tilemap", "acacia-tilemap3d"] }),
    );
    session.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    assert!(session.new_world(Some("assets/worlds/main.acacia".into())).is_success());

    // Create 2D Wang tileset.
    dispatch(
        &mut session,
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
        json!({ "path": "assets/roads.png", "bytes": BASE64.encode(png_128x32()), "undoLabel": "png" }),
    );
    std::fs::write(project.join("assets/roads.tsx"), ROADS_TSX).unwrap();
    dispatch(
        &mut session,
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
        json!({
            "path": "assets/roads.tilesetimport",
            "bytes": BASE64.encode(b"[tileset]\nmode = \"tiled_json\"\nsource = \"roads.tsx\"\n"),
            "undoLabel": "import"
        }),
    );
    let tileset_2d_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.kind == "acacia.tilemap.tileset")
        .expect("2D tileset")
        .id
        .clone();

    // Create 3D tileset with vertical peering + rotation + an empty terrain (index 2).
    let mesh = dispatch(
        &mut session,
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
        json!({
            "path": "assets/cube.mesh",
            "bytes": BASE64.encode(acacia_mesh::encode_mesh(&acacia_mesh::primitives::cube_mesh()).unwrap()),
            "undoLabel": "mesh"
        }),
    )
    .as_str()
    .unwrap()
    .to_string();
    let material = dispatch(
        &mut session,
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
        json!({
            "path": "assets/mat.acaciadata",
            "bytes": BASE64.encode(
                b"type = \"acacia.material.unlitmaterial\"\nbase_color = [1.0,1.0,1.0,1.0]\nalpha_mode = \"opaque\"\n"
            ),
            "undoLabel": "mat"
        }),
    )
    .as_str()
    .unwrap()
    .to_string();
    let tileset_3d_src = format!(
        r#"type = "acacia.tilemap.tileset3d"
[[auto_tile_sets]]
name = "Structure"
mode = "sides"
[auto_tile_sets.transforms]
rotate = true
prefer_untransformed = true
[[auto_tile_sets.terrains]]
name = "Wall"
color = [1.0, 1.0, 1.0, 1.0]
[[auto_tile_sets.terrains]]
name = "Floor"
color = [0.2, 0.8, 0.2, 1.0]
[[auto_tile_sets.terrains]]
name = "Missing"
color = [1.0, 0.0, 0.0, 1.0]

[[tiles]]
id = 0
name = "WallSolo"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [-1, -1, -1, -1, -1, -1, -1, -1]

[[tiles]]
id = 1
name = "WallEnd"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [0, -1, -1, -1, -1, -1, -1, -1]

[[tiles]]
id = 2
name = "WallOnFloor"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 0
peering = [-1, -1, -1, -1, -1, -1, -1, -1]
below = 1

[[tiles]]
id = 3
name = "Floor"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 1
peering = [-1, -1, -1, -1, -1, -1, -1, -1]

[[tiles]]
id = 4
name = "FloorUnderWall"
[[tiles.parts]]
mesh = "{mesh}"
material = "{material}"
[tiles.auto_tile]
set = 0
terrain = 1
peering = [-1, -1, -1, -1, -1, -1, -1, -1]
above = 0
"#
    );
    let tileset_3d_id = dispatch(
        &mut session,
        api::EDITOR_SESSION_ASSETS_WRITE_BYTES,
        json!({
            "path": "assets/structure.acaciadata",
            "bytes": BASE64.encode(tileset_3d_src.as_bytes()),
            "undoLabel": "tileset3d"
        }),
    )
    .as_str()
    .unwrap()
    .to_string();

    // Write C# scripts and build project scripts.
    std::fs::create_dir_all(project.join("assets/scripts/csharp")).unwrap();
    std::fs::write(project.join("assets/scripts/csharp/AutoTile2DParity.cs"), SCRIPT_2D).unwrap();
    std::fs::write(project.join("assets/scripts/csharp/AutoTile3DParity.cs"), SCRIPT_3D).unwrap();
    let built = session.build_scripts();
    assert!(built.is_success(), "build_scripts failed: {built:?}");

    // Spawn Map2D and Map3D nodes with tilesets and scripts attached.
    let (res2d, node2d) = session.create_node_with_preset("Map2D", &["Tilemap2D"], NodeDimension::D2);
    assert!(res2d.is_success(), "{res2d:?}");
    let node2d = node2d.unwrap();
    dispatch(
        &mut session,
        api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        json!({
            "node": node2d,
            "componentType": {"stableId": "acacia.render2d.Tilemap2D", "displayName": "Tilemap 2D"},
            "path": "Tileset",
            "value": {"kind": "Value", "value": {"asset": tileset_2d_id}}
        }),
    );
    assert!(session.attach_script_to_node(&node2d, "AutoTile2DParity").is_success());

    let (res3d, node3d) = session.create_node_with_preset("Map3D", &["Tilemap3D"], NodeDimension::D3);
    assert!(res3d.is_success(), "{res3d:?}");
    let node3d = node3d.unwrap();
    dispatch(
        &mut session,
        api::EDITOR_SESSION_INSPECTOR_SET_VALUE,
        json!({
            "node": node3d,
            "componentType": {"stableId": "acacia.tilemap.Tilemap3D", "displayName": "Tilemap 3D"},
            "path": "Tileset",
            "value": {"kind": "Value", "value": {"asset": tileset_3d_id}}
        }),
    );
    assert!(session.attach_script_to_node(&node3d, "AutoTile3DParity").is_success());
    assert!(session.save_world().is_success());

    let manifest_path = acacia_project::manifest::find_project_manifest(&project).unwrap();
    let manifest_src = std::fs::read_to_string(&manifest_path).unwrap();
    let mut manifest = toml::from_str::<toml::Table>(&manifest_src).unwrap();
    let graphics = manifest
        .entry("graphics")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .unwrap();
    graphics.insert(
        "software_adapter".to_owned(),
        toml::Value::String(crate::manifest_software_adapter().to_owned()),
    );
    std::fs::write(&manifest_path, toml::to_string_pretty(&manifest).unwrap()).unwrap();

    // Run the C# scripts in RuntimePlayBackend.
    let world = session.to_node_file().unwrap();
    let mut backend = RuntimePlayBackend::new(&["acacia-tilemap", "acacia-tilemap3d"]);
    backend
        .set_viewport(PlayViewport {
            width: 320,
            height: 240,
            ..PlayViewport::default()
        })
        .unwrap();
    let enter = backend.enter(PlaySessionStart::new(&world, &project)).unwrap();
    assert!(
        enter.logs.iter().any(|log| log.message.contains("Loaded C# scripts")),
        "C# scripts must load: {:?}",
        enter.logs
    );

    let mut snapshot = world;
    for _ in 0..20 {
        backend.step(1).unwrap();
        snapshot = backend.snapshot().unwrap();
        let s2 = script_str(&snapshot, "Map2D", "AutoTile2DParity", "Status");
        let s3 = script_str(&snapshot, "Map3D", "AutoTile3DParity", "Status");
        if !s2.is_empty() && !s3.is_empty() {
            break;
        }
    }
    assert_eq!(script_str(&snapshot, "Map2D", "AutoTile2DParity", "Status"), "ok");
    assert_eq!(script_str(&snapshot, "Map3D", "AutoTile3DParity", "Status"), "ok");

    // Compute exact Rust solver results via TileData.Query (delegating directly to Rust runtime).
    let mut d2 = query_tile_data(&mut session, "2d", json!({"bytes": null, "operation": {"kind": "new"}}))
        .as_str()
        .unwrap()
        .to_string();
    d2 = query_tile_data(
        &mut session,
        "2d",
        json!({
            "bytes": d2,
            "operation": {
                "kind": "autoTileSet", "tileset": tileset_2d_id, "seed": 42, "set": 0, "terrain": 0,
                "cells": [[0, 0]], "projection": "Orthogonal", "staggerAxis": "Y", "staggerIndex": "Odd"
            }
        }),
    )
    .as_str()
    .unwrap()
    .to_string();
    d2 = query_tile_data(
        &mut session,
        "2d",
        json!({
            "bytes": d2,
            "operation": {
                "kind": "autoTileSet", "tileset": tileset_2d_id, "seed": 42, "set": 0, "terrain": 0,
                "cells": [[2, 0], [1, 0]], "projection": "Orthogonal", "staggerAxis": "Y", "staggerIndex": "Odd"
            }
        }),
    )
    .as_str()
    .unwrap()
    .to_string();
    let dump_2d = |session: &mut EditorSession, bytes: &str| -> String {
        (0..3)
            .map(|x| {
                let c = query_tile_data(
                    session,
                    "2d",
                    json!({"bytes": bytes, "operation": {"kind": "get", "cell": [x, 0]}}),
                );
                format!("{}:{}:{}", c["tile"], c["flips"], c["tint"])
            })
            .collect::<Vec<_>>()
            .join(";")
    };
    let rust_mid_2d = dump_2d(&mut session, &d2);
    d2 = query_tile_data(
        &mut session,
        "2d",
        json!({
            "bytes": d2,
            "operation": {
                "kind": "autoTileErase", "tileset": tileset_2d_id, "seed": 42, "set": 0,
                "cells": [[1, 0]], "projection": "Orthogonal", "staggerAxis": "Y", "staggerIndex": "Odd"
            }
        }),
    )
    .as_str()
    .unwrap()
    .to_string();
    let rust_final_2d = dump_2d(&mut session, &d2);

    assert_eq!(
        script_str(&snapshot, "Map2D", "AutoTile2DParity", "MidCells"),
        rust_mid_2d
    );
    assert_eq!(
        script_str(&snapshot, "Map2D", "AutoTile2DParity", "FinalCells"),
        rust_final_2d
    );

    let mut d3 = query_tile_data(&mut session, "3d", json!({"bytes": null, "operation": {"kind": "new"}}))
        .as_str()
        .unwrap()
        .to_string();
    for (cells, terrain) in [
        (json!([[0, 0, 0]]), 1u32),
        (json!([[0, 1, 0]]), 0u32),
        (json!([[2, 0, 0], [1, 0, 0]]), 0u32),
    ] {
        d3 = query_tile_data(
            &mut session,
            "3d",
            json!({
                "bytes": d3,
                "operation": {
                    "kind": "autoTileSet", "tileset": tileset_3d_id, "seed": 99, "set": 0, "terrain": terrain,
                    "cells": cells, "cellLayout": "Square", "staggerAxis": "Y", "staggerIndex": "Odd"
                }
            }),
        )
        .as_str()
        .unwrap()
        .to_string();
    }
    let dump_3d = |session: &mut EditorSession, bytes: &str| -> String {
        [[0, 0, 0], [0, 1, 0], [1, 0, 0], [2, 0, 0]]
            .into_iter()
            .map(|cell| {
                let c = query_tile_data(
                    session,
                    "3d",
                    json!({"bytes": bytes, "operation": {"kind": "get", "cell": cell}}),
                );
                format!("{}:{}", c["tile"], c["orientation"])
            })
            .collect::<Vec<_>>()
            .join(";")
    };
    let rust_mid_3d = dump_3d(&mut session, &d3);
    d3 = query_tile_data(
        &mut session,
        "3d",
        json!({
            "bytes": d3,
            "operation": {
                "kind": "autoTileErase", "tileset": tileset_3d_id, "seed": 99, "set": 0,
                "cells": [[0, 1, 0]], "cellLayout": "Square", "staggerAxis": "Y", "staggerIndex": "Odd"
            }
        }),
    )
    .as_str()
    .unwrap()
    .to_string();
    let rust_final_3d = dump_3d(&mut session, &d3);

    assert_eq!(
        script_str(&snapshot, "Map3D", "AutoTile3DParity", "MidCells"),
        rust_mid_3d
    );
    assert_eq!(
        script_str(&snapshot, "Map3D", "AutoTile3DParity", "FinalCells"),
        rust_final_3d
    );
}
