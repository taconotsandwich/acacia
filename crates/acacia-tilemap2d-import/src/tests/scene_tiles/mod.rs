use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;

use acacia_asset::{AssetKey, AssetRegistryError, ImportAnalyzeRequest, ImportOutput, Importer};
use acacia_core::AssetId;
use acacia_tilemap::tileset::StoredTileset2D;
use image::ImageEncoder;

use crate::{TiledMapImporter, TilesetImporter};

const DOOR_KEY: &str = "project://assets/scenes/door.acacia";
const CHEST_KEY: &str = "project://assets/scenes/chest.acacia";

/// A project folder with a 4x1 tile image, the source `name` and the node
/// files and other sources of `files`, where the assets of `known` exist.
struct Project {
    root: PathBuf,
    cache: PathBuf,
    request: ImportAnalyzeRequest,
}

impl Project {
    fn new(name: &str, source: &str, files: &[(&str, String)], known: &[(&str, AssetId)]) -> Self {
        let base = std::env::temp_dir().join(format!("acacia-scene-tile-import-{}", AssetId::new()));
        fs::create_dir_all(base.join("assets")).expect("project folder");
        let base = base.canonicalize().expect("canonical project folder");
        let root = base.join("assets");
        let cache = base.join("cache");
        fs::create_dir_all(&cache).expect("cache folder");

        let pixels: Vec<u8> = (0..64 * 16).flat_map(|_| [80, 120, 160, 255]).collect();
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&pixels, 64, 16, image::ExtendedColorType::Rgba8)
            .expect("encode png");
        fs::write(root.join("terrain.png"), png).expect("write png");
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("file folder")).expect("file folder");
            fs::write(path, text).expect("write file");
        }
        let source_path = root.join(name);
        fs::write(&source_path, source).expect("write source");

        let asset_id = AssetId::new();
        let source_key = AssetKey::project(format!("assets/{name}")).unwrap();
        let mut keys = BTreeMap::from([(source_key.clone(), asset_id)]);
        for (key, id) in known {
            keys.insert(AssetKey::parse(*key).unwrap(), *id);
        }
        let request = ImportAnalyzeRequest::new(
            asset_id,
            source_key,
            source_path.to_string_lossy().into_owned(),
            root.to_string_lossy().into_owned(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            keys,
        )
        .unwrap();
        Self { root, cache, request }
    }

    /// Analyze and run the import, and hand back the dependencies analysis
    /// declared and the one tileset the import wrote.
    fn import(&self, importer: &dyn Importer) -> Result<(HashSet<AssetId>, ImportOutput, StoredTileset2D), String> {
        let analysis = importer.analyze(&self.request).map_err(|error| error.to_string())?;
        let declared = analysis.asset_dependencies().iter().copied().collect();
        let execute = acacia_import_test_support::test_execute_request(importer, &self.request, &analysis, &self.cache);
        let result = importer
            .execute(&execute, &mut ())
            .map_err(|error: AssetRegistryError| error.to_string())?;
        let output = result
            .outputs
            .into_iter()
            .find(|output| output.type_name == "acacia.tilemap.tileset")
            .expect("tileset output");
        let bytes = fs::read(&output.output_path).expect("read tileset");
        let stored = acacia_binary::from_value(acacia_binary::binary_value::decode(&bytes).expect("decode tileset"))
            .expect("stored tileset");
        Ok((declared, output, stored))
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.root.parent().expect("project folder"));
    }
}

/// A node file with `roots` root nodes.
fn node_file(roots: usize) -> String {
    let mut text = format!(
        "[node_file]\nid = \"00000000-0000-0000-0000-0000000000a1\"\nname = \"Door\"\nformat_version = {}\n",
        acacia_node::NODE_FILE_FORMAT
    );
    for root in 0..roots {
        text.push_str(&format!(
            "\n[[node]]\nid = \"00000000-0000-0000-0000-0000000001{root:02x}\"\nname = \"Root\"\ndimension = \"2d\"\n\n\
             [node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n"
        ));
    }
    text
}

fn grid_descriptor(tiles: &str) -> String {
    format!("[tileset]\nmode = \"grid\"\ncell_size = [16, 16]\n{tiles}")
}

fn tiled_tileset(tiles: &str) -> String {
    format!(
        r#"{{"version":"1.10","name":"Terrain","tilewidth":16,"tileheight":16,
            "tilecount":4,"columns":4,"image":"terrain.png","tiles":[{tiles}]}}"#
    )
}

const TILED_DESCRIPTOR: &str = "[tileset]\nmode = \"tiled_json\"\nsource = \"terrain.tsj\"\n";

#[test]
fn descriptor_scene_and_draw_reach_the_stored_tileset_and_its_dependencies() {
    let door = AssetId::new();
    let chest = AssetId::new();
    let descriptor = grid_descriptor(&format!(
        "[[tile]]\nid = 1\nscene = \"{DOOR_KEY}\"\ndraw = false\n\
         [[tile]]\nid = 2\nscene = \"{chest}\"\n\
         [[tile]]\nid = 3\ndraw = false\n"
    ));
    let project = Project::new(
        "terrain.tilesetimport",
        &descriptor,
        &[],
        &[(DOOR_KEY, door), (CHEST_KEY, chest)],
    );

    let (declared, output, stored) = project.import(&TilesetImporter).expect("import");

    assert_eq!(declared, HashSet::from([door, chest]));
    let scenes: Vec<_> = stored.tiles.iter().map(|tile| (tile.scene, tile.draw)).collect();
    assert_eq!(
        scenes,
        [(None, true), (Some(door), false), (Some(chest), true), (None, false)]
    );
    assert_eq!(output.dependencies.len(), 3, "the atlas and the two scenes");
    assert!(output.dependencies.contains(&door));
    assert!(output.dependencies.contains(&chest));
}

#[test]
fn two_tiles_with_one_scene_depend_on_it_once() {
    let door = AssetId::new();
    let descriptor = grid_descriptor(&format!(
        "[[tile]]\nid = 0\nscene = \"{DOOR_KEY}\"\n[[tile]]\nid = 1\nscene = \"{DOOR_KEY}\"\n"
    ));
    let project = Project::new("terrain.tilesetimport", &descriptor, &[], &[(DOOR_KEY, door)]);

    let (declared, output, stored) = project.import(&TilesetImporter).expect("import");

    assert_eq!(declared, HashSet::from([door]));
    assert_eq!(stored.tiles[0].scene, Some(door));
    assert_eq!(stored.tiles[1].scene, Some(door));
    assert_eq!(output.dependencies.iter().filter(|id| **id == door).count(), 1);
}

#[test]
fn a_scene_that_names_no_asset_fails_with_the_tile_and_the_reference() {
    let descriptor = grid_descriptor(&format!("[[tile]]\nid = 2\nscene = \"{DOOR_KEY}\"\n"));
    let project = Project::new("terrain.tilesetimport", &descriptor, &[], &[]);

    let error = project.import(&TilesetImporter).unwrap_err();

    assert_eq!(
        error,
        format!("import error: tile 2: the scene '{DOOR_KEY}' names no asset in the project")
    );
}

#[test]
fn a_node_file_is_refused_unless_it_holds_exactly_one_root() {
    let door = AssetId::new();
    let descriptor = grid_descriptor(&format!("[[tile]]\nid = 2\nscene = \"{DOOR_KEY}\"\n"));
    for (roots, refused) in [(0, true), (1, false), (2, true)] {
        let project = Project::new(
            "terrain.tilesetimport",
            &descriptor,
            &[("scenes/door.acacia", node_file(roots))],
            &[(DOOR_KEY, door)],
        );
        let outcome = project.import(&TilesetImporter);
        if refused {
            assert_eq!(
                outcome.unwrap_err(),
                format!(
                    "import error: tile 2: the scene '{DOOR_KEY}' has {roots} root nodes; \
                     a scene tile spawns exactly one"
                )
            );
        } else {
            assert_eq!(outcome.expect("one root imports").2.tiles[2].scene, Some(door));
        }
    }
}

#[test]
fn only_a_node_file_of_the_project_is_read_for_its_roots() {
    let scene = AssetId::new();
    for key in [
        "project://assets/scenes/door.glb",
        "project://assets/scenes/door.acacia#part",
    ] {
        let descriptor = grid_descriptor(&format!("[[tile]]\nid = 2\nscene = \"{key}\"\n"));
        let source_key = key.split_once('#').map_or(key, |(source, _)| source);
        let file = source_key.strip_prefix("project://assets/").unwrap();
        let project = Project::new(
            "terrain.tilesetimport",
            &descriptor,
            &[(file, node_file(2))],
            &[(source_key, scene)],
        );
        let (declared, _, stored) = project.import(&TilesetImporter).expect("import");
        assert_eq!(declared.len(), 1, "{key}");
        assert_eq!(stored.tiles[2].scene, declared.iter().next().copied(), "{key}");
    }
}

#[test]
fn tiled_tile_properties_name_the_scene_by_reference_or_by_file() {
    let door = AssetId::new();
    let chest = AssetId::new();
    let tileset = tiled_tileset(&format!(
        r#"{{"id":0,"properties":[
               {{"name":"acacia.scene","type":"file","value":"../scenes/door.acacia"}},
               {{"name":"acacia.draw","type":"bool","value":false}}]}},
           {{"id":2,"properties":[{{"name":"acacia.scene","type":"string","value":"{chest}"}}]}},
           {{"id":3,"properties":[{{"name":"acacia.draw","type":"bool","value":false}}]}}"#
    ));
    let project = Project::new(
        "tiles/terrain.tilesetimport",
        TILED_DESCRIPTOR,
        &[
            ("tiles/terrain.tsj", tileset),
            ("scenes/door.acacia", node_file(1)),
        ],
        &[(DOOR_KEY, door), (CHEST_KEY, chest)],
    );
    fs::copy(project.root.join("terrain.png"), project.root.join("tiles/terrain.png")).expect("tile image");

    let (declared, output, stored) = project.import(&TilesetImporter).expect("import");

    assert_eq!(declared, HashSet::from([door, chest]));
    let scenes: Vec<_> = stored.tiles.iter().map(|tile| (tile.scene, tile.draw)).collect();
    assert_eq!(
        scenes,
        [(Some(door), false), (None, true), (Some(chest), true), (None, false)]
    );
    assert_eq!(output.dependencies.len(), 3, "the atlas and the two scenes");
    assert!(output.dependencies.contains(&door));
    assert!(output.dependencies.contains(&chest));
}

#[test]
fn tiled_scene_and_draw_properties_of_another_type_fail_the_import() {
    for (property, message) in [
        (
            r#"{"name":"acacia.scene","type":"int","value":3}"#,
            "import error: tile 1: acacia.scene must be a nonempty string or file property, got Int(3)",
        ),
        (
            r#"{"name":"acacia.scene","type":"string","value":""}"#,
            "import error: tile 1: acacia.scene must be a nonempty string or file property, got String(\"\")",
        ),
        (
            r#"{"name":"acacia.scene","type":"file","value":""}"#,
            "import error: tile 1: acacia.scene must be a nonempty string or file property, got File(\"\")",
        ),
        (
            r#"{"name":"acacia.draw","type":"string","value":"no"}"#,
            "import error: tile 1: acacia.draw must be a bool property, got String(\"no\")",
        ),
    ] {
        let tileset = tiled_tileset(&format!(r#"{{"id":1,"properties":[{property}]}}"#));
        let project = Project::new(
            "terrain.tilesetimport",
            TILED_DESCRIPTOR,
            &[("terrain.tsj", tileset)],
            &[],
        );
        assert_eq!(project.import(&TilesetImporter).unwrap_err(), message);
    }
}

#[test]
fn a_tiled_scene_file_must_exist_below_the_asset_root() {
    let property = |path: &str| {
        tiled_tileset(&format!(
            r#"{{"id":1,"properties":[{{"name":"acacia.scene","type":"file","value":"{path}"}}]}}"#
        ))
    };
    let project = Project::new(
        "terrain.tilesetimport",
        TILED_DESCRIPTOR,
        &[("terrain.tsj", property("scenes/gone.acacia"))],
        &[],
    );
    let error = project.import(&TilesetImporter).unwrap_err();
    assert!(
        error.starts_with("import error: tile 1: acacia.scene names the file 'scenes/gone.acacia', which cannot be read: "),
        "{error}"
    );

    let project = Project::new(
        "terrain.tilesetimport",
        TILED_DESCRIPTOR,
        &[("terrain.tsj", property("../outside.acacia"))],
        &[],
    );
    fs::write(project.root.parent().unwrap().join("outside.acacia"), node_file(1)).expect("outside file");
    let error = project.import(&TilesetImporter).unwrap_err();
    assert_eq!(
        error,
        format!(
            "import error: tile 1: acacia.scene names the file '../outside.acacia', \
             which is not below the asset root '{}'",
            project.root.display()
        )
    );
}

#[test]
fn a_tiled_map_stores_the_scene_of_an_embedded_and_an_external_tileset() {
    let door = AssetId::new();
    let chest = AssetId::new();
    let external = tiled_tileset(&format!(
        r#"{{"id":1,"properties":[{{"name":"acacia.scene","type":"file","value":"../scenes/chest.acacia"}}]}}"#
    ));
    let map = format!(
        r#"{{"version":"1.10","tiledversion":"1.10.0","orientation":"orthogonal","renderorder":"right-down",
            "width":2,"height":1,"tilewidth":16,"tileheight":16,"infinite":false,
            "tilesets":[
                {{"firstgid":1,"name":"Terrain","tilewidth":16,"tileheight":16,"tilecount":4,"columns":4,
                  "image":"terrain.png","imagewidth":64,"imageheight":16,
                  "tiles":[{{"id":3,"properties":[
                      {{"name":"acacia.scene","type":"string","value":"{DOOR_KEY}"}},
                      {{"name":"acacia.draw","type":"bool","value":false}}]}}]}},
                {{"firstgid":5,"source":"tiles/props.tsj"}}],
            "layers":[{{"type":"tilelayer","id":1,"name":"ground","width":2,"height":1,
                       "encoding":"csv","data":[4,6]}}]}}"#
    );
    let project = Project::new(
        "level.tmj",
        &map,
        &[
            ("tiles/props.tsj", external),
            ("scenes/chest.acacia", node_file(1)),
        ],
        &[(DOOR_KEY, door), (CHEST_KEY, chest)],
    );
    fs::copy(project.root.join("terrain.png"), project.root.join("tiles/terrain.png")).expect("tile image");

    let analysis = TiledMapImporter.analyze(&project.request).expect("analyze");
    assert_eq!(
        analysis.asset_dependencies().iter().copied().collect::<HashSet<_>>(),
        HashSet::from([door, chest])
    );
    let execute = acacia_import_test_support::test_execute_request(
        &TiledMapImporter,
        &project.request,
        &analysis,
        &project.cache,
    );
    let result = TiledMapImporter.execute(&execute, &mut ()).expect("import");
    let tilesets: Vec<(Vec<AssetId>, StoredTileset2D)> = result
        .outputs
        .iter()
        .filter(|output| output.type_name == "acacia.tilemap.tileset")
        .map(|output| {
            let bytes = fs::read(&output.output_path).expect("read tileset");
            let value = acacia_binary::binary_value::decode(&bytes).expect("decode tileset");
            (
                output.dependencies.clone(),
                acacia_binary::from_value(value).expect("stored tileset"),
            )
        })
        .collect();

    assert_eq!(tilesets.len(), 2);
    let (embedded_deps, embedded) = &tilesets[0];
    assert_eq!((embedded.tiles[3].scene, embedded.tiles[3].draw), (Some(door), false));
    assert!(embedded_deps.contains(&door) && !embedded_deps.contains(&chest));
    let (external_deps, external) = &tilesets[1];
    assert_eq!((external.tiles[1].scene, external.tiles[1].draw), (Some(chest), true));
    assert!(external_deps.contains(&chest) && !external_deps.contains(&door));
}

#[test]
fn a_tiled_map_fails_when_a_tile_scene_names_no_asset() {
    let map = format!(
        r#"{{"version":"1.10","tiledversion":"1.10.0","orientation":"orthogonal","renderorder":"right-down",
            "width":1,"height":1,"tilewidth":16,"tileheight":16,"infinite":false,
            "tilesets":[
                {{"firstgid":1,"name":"Terrain","tilewidth":16,"tileheight":16,"tilecount":4,"columns":4,
                  "image":"terrain.png","imagewidth":64,"imageheight":16,
                  "tiles":[{{"id":3,"properties":[
                      {{"name":"acacia.scene","type":"string","value":"{DOOR_KEY}"}}]}}]}}],
            "layers":[{{"type":"tilelayer","id":1,"name":"ground","width":1,"height":1,
                       "encoding":"csv","data":[4]}}]}}"#
    );
    let project = Project::new("level.tmj", &map, &[], &[]);

    let error = TiledMapImporter.analyze(&project.request).unwrap_err();

    assert_eq!(
        error.to_string(),
        format!("import error: tile 3: the scene '{DOOR_KEY}' names no asset in the project")
    );
}
