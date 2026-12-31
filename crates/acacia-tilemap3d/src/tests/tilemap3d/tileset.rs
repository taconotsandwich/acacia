use acacia_core::{Asset, AssetId};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::{Quat, Vec3};

use crate::{TileBox3D, TileCollision3D, TileNavigationSource3D, Tileset3D, Tileset3DLoader};

const MESH: &str = "6f3a1f0e-2c4b-4d6e-8f10-111111111111";
const MESH_B: &str = "6f3a1f0e-2c4b-4d6e-8f10-222222222222";
const MATERIAL: &str = "6f3a1f0e-2c4b-4d6e-8f10-333333333333";
const PREVIEW: &str = "6f3a1f0e-2c4b-4d6e-8f10-444444444444";

fn id(text: &str) -> AssetId {
    text.parse().unwrap()
}

fn load(source: &str) -> (Result<Tileset3D, AssetError>, Vec<AssetId>) {
    let value: acacia_binary::Value = toml::from_str(source).unwrap();
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    let result = Tileset3DLoader.load(&bytes, &mut ctx);
    (result, ctx.dependencies)
}

fn part(mesh: &str) -> String {
    format!("[[tiles.parts]]\nmesh = \"{mesh}\"\nmaterial = \"{MATERIAL}\"\n")
}

/// What a tile part drawing `mesh` asks for: the mesh, and the material only in
/// a build that draws.
fn part_dependencies(mesh: &str) -> Vec<AssetId> {
    [
        id(mesh),
        #[cfg(feature = "render-3d")]
        id(MATERIAL),
    ]
    .to_vec()
}

fn rejection(source: &str) -> String {
    match load(source).0 {
        Ok(tileset) => panic!("loaded {tileset:?}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn tileset3d_loads_its_tiles_sorted_with_the_dependencies_of_their_parts() {
    let source = format!(
        "type = \"{}\"\n\
         [[tiles]]\nid = 7\nname = \"Ramp\"\npreview = \"{PREVIEW}\"\n\
         collision = \"mesh\"\ncollision_mesh = \"{MESH_B}\"\nnavigation = \"mesh\"\n\
         navigation_area = 3\nshadow_casting_mode = \"TwoSided\"\n\
         [tiles.properties]\nwalkable = true\ncost = 2\n\
         [[tiles.parts]]\nmesh = \"{MESH}\"\nmaterial = \"{MATERIAL}\"\n\
         translation = [0.0, 0.5, 0.0]\nrotation = [0.0, 0.0, 2.0, 0.0]\nscale = [2.0, 1.0, 1.0]\n\
         [[tiles]]\nid = 0\nbox = {{ center = [0.0, 0.25, 0.0], size = [1.0, 0.5, 1.0] }}\n{}",
        Tileset3D::TYPE_NAME,
        part(MESH),
    );
    let (result, dependencies) = load(&source);
    let tileset = result.unwrap();

    assert_eq!(dependencies, [part_dependencies(MESH), vec![id(MESH_B)]].concat());
    let ids: Vec<u32> = tileset.all_tiles().iter().map(|tile| tile.id).collect();
    assert_eq!(ids, vec![0, 7]);
    assert!(tileset.tile_by_id(1).is_none());

    let floor = tileset.tile_by_id(0).unwrap();
    assert_eq!(floor.preview, AssetId::NIL);
    assert_eq!(
        floor.collision,
        TileCollision3D::Box(Some(TileBox3D {
            center: Vec3::new(0.0, 0.25, 0.0),
            size: Vec3::new(1.0, 0.5, 1.0),
        }))
    );
    assert_eq!(floor.navigation, TileNavigationSource3D::Collision);
    assert_eq!(floor.shadow_casting_mode, acacia_core::ShadowCastingMode::On);
    assert_eq!(floor.parts[0].transform, glam::Affine3A::IDENTITY);

    let ramp = tileset.tile_by_id(7).unwrap();
    assert_eq!(ramp.name, "Ramp");
    assert_eq!(ramp.preview, id(PREVIEW));
    assert_eq!(ramp.collision, TileCollision3D::Mesh(Some(id(MESH_B))));
    assert_eq!(ramp.navigation, TileNavigationSource3D::Mesh);
    assert_eq!(ramp.navigation_area, Some(3));
    assert_eq!(ramp.shadow_casting_mode, acacia_core::ShadowCastingMode::TwoSided);
    assert_eq!(ramp.properties["walkable"], acacia_binary::Value::Boolean(true));
    let (scale, rotation, translation) = ramp.parts[0].transform.to_scale_rotation_translation();
    assert!(scale.abs_diff_eq(Vec3::new(2.0, 1.0, 1.0), 1e-6));
    assert!(rotation.abs_diff_eq(Quat::from_rotation_z(std::f32::consts::PI), 1e-6));
    assert!(translation.abs_diff_eq(Vec3::new(0.0, 0.5, 0.0), 1e-6));
}

#[test]
fn tileset3d_loader_rejects_tiles_it_cannot_draw_or_collide() {
    let tile = |id: u32, extra: &str, parts: &str| format!("[[tiles]]\nid = {id}\n{extra}\n{parts}");
    let cases = [
        (
            format!("{}{}", tile(1, "", &part(MESH)), tile(1, "", &part(MESH))),
            "tile id 1 is used by more than one tile",
        ),
        (tile(2, "", ""), "tile 2 has no parts and no scene"),
        (
            tile(2, &format!("scene = \"{}\"", AssetId::NIL), ""),
            "tile 2 has no parts and no scene",
        ),
        (
            tile(3, "", &part(&AssetId::NIL.to_string())),
            "tile 3 part 0 has no mesh",
        ),
        (
            tile(4, "", &format!("{}rotation = [0.0, 0.0, 0.0, 0.0]\n", part(MESH))),
            "tile 4 part 0 rotation",
        ),
        (
            tile(5, "", &format!("{}scale = [1.0, 1e300, 1.0]\n", part(MESH))),
            "tile 5 part 0 transform is not finite",
        ),
        (
            tile(
                6,
                "collision = \"none\"\nbox = { center = [0.0, 0.0, 0.0], size = [1.0, 1.0, 1.0] }",
                &part(MESH),
            ),
            "tile 6 has no collision but sets",
        ),
        (
            tile(7, &format!("collision_mesh = \"{MESH_B}\""), &part(MESH)),
            "tile 7 has box collision but sets `collision_mesh`",
        ),
        (
            tile(
                8,
                "collision = \"mesh\"\nbox = { center = [0.0, 0.0, 0.0], size = [1.0, 1.0, 1.0] }",
                &part(MESH),
            ),
            "tile 8 has mesh collision but sets `box`",
        ),
        (
            tile(
                9,
                "box = { center = [0.0, 0.0, 0.0], size = [1.0, 0.0, 1.0] }",
                &part(MESH),
            ),
            "tile 9 box",
        ),
        (
            tile(10, "collision = \"mesh\"", &format!("{}color = 1\n", part(MESH))),
            "color",
        ),
        (tile(11, "casts_shadows = false", &part(MESH)), "casts_shadows"),
        (
            "type = \"acacia.tilemap.tileset2d\"\n".to_string(),
            "tileset type is 'acacia.tilemap.tileset2d'",
        ),
    ];
    for (source, expected) in cases {
        let error = rejection(&source);
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn tileset3d_mesh_collision_defaults_to_the_part_meshes() {
    let source = format!("[[tiles]]\nid = 0\ncollision = \"mesh\"\n{}", part(MESH));
    let (result, dependencies) = load(&source);
    let tileset = result.unwrap();
    assert_eq!(tileset.tile_by_id(0).unwrap().collision, TileCollision3D::Mesh(None));
    assert_eq!(dependencies, part_dependencies(MESH));
}

#[cfg(feature = "authoring")]
#[test]
fn tileset3d_source_roundtrips_and_reuses_runtime_validation() {
    use crate::StoredTileset3D;
    let source = format!(
        "[[tiles]]\nid = 9\nname = \"Arch\"\ncollision = \"mesh\"\nshadow_casting_mode = \"ShadowsOnly\"\n[tiles.properties]\ncost = 3\n{}translation = [3.0, -2.0, 1.0]\nrotation = [0.0, 0.0, 0.70710677, 0.70710677]\nscale = [2.0, 3.0, 4.0]\n",
        part(MESH)
    );
    let mut stored: StoredTileset3D = toml::from_str(&source).unwrap();
    let encoded = stored.to_source().unwrap();
    stored.type_name = Some(Tileset3D::TYPE_NAME.into());
    assert_eq!(toml::from_str::<StoredTileset3D>(&encoded).unwrap(), stored);
    let (roundtrip, dependencies) = load(&encoded);
    assert_eq!(roundtrip.unwrap(), load(&source).0.unwrap());
    assert_eq!(dependencies, part_dependencies(MESH));
    stored.tiles[0].parts[0].material = AssetId::NIL;
    let error = stored.to_source().unwrap_err();
    assert!(matches!(
        error,
        crate::Tileset3DError::MissingMaterial {
            tile_id: 9,
            part_index: 0
        }
    ));
    assert!(error.to_string().contains("has no material"));
}

#[cfg(feature = "authoring")]
#[test]
fn tileset3d_auto_tiles_roundtrip_toml_and_validate() {
    use crate::{StoredTileset3D, Tileset3DError};

    let source = format!(
        "[[auto_tile_sets]]\n\
         name = \"Dungeon\"\n\
         mode = \"sides\"\n\
         [auto_tile_sets.transforms]\n\
         rotate = true\n\
         prefer_untransformed = true\n\
         [[auto_tile_sets.terrains]]\n\
         name = \"Floor\"\n\
         color = [0.3, 0.3, 0.3, 1.0]\n\
         [[auto_tile_sets.terrains]]\n\
         name = \"Wall\"\n\
         color = [0.7, 0.7, 0.8, 1.0]\n\
         [[tiles]]\nid = 0\n{}\
         [tiles.auto_tile]\nset = 0\nterrain = 0\npeering = [-1, -1, -1, -1, -1, -1, -1, -1]\nabove = 1\n\
         [[tiles]]\nid = 1\n{}\
         [tiles.auto_tile]\nset = 0\nterrain = 1\npeering = [1, -1, -1, -1, -1, -1, -1, -1]\nbelow = 0\nweight = 2.0\n",
        part(MESH),
        part(MESH_B),
    );
    let stored: StoredTileset3D = toml::from_str(&source).unwrap();
    let encoded = stored.to_source().unwrap();
    let (loaded, _) = load(&encoded);
    let tileset = loaded.unwrap();
    assert_eq!(tileset.auto_tile_sets().len(), 1);
    assert_eq!(tileset.auto_tile_sets()[0].name, "Dungeon");
    assert!(tileset.auto_tile_sets()[0].transforms.rotate);
    assert_eq!(tileset.tile_by_id(0).unwrap().auto_tile.unwrap().above, Some(1));
    assert_eq!(tileset.tile_by_id(1).unwrap().auto_tile.unwrap().below, Some(0));
    assert_eq!(tileset.tile_by_id(1).unwrap().auto_tile.unwrap().weight, 2.0);

    let mut bad_slot = stored.clone();
    bad_slot.tiles[1].auto_tile.as_mut().unwrap().peering[4] = 1;
    let err = bad_slot.to_source().unwrap_err();
    assert!(
        matches!(err, Tileset3DError::InvalidAutoTile { tile_id: 1, .. }),
        "expected InvalidAutoTile, got {err:?}"
    );

    let mut bad_color = stored;
    bad_color.auto_tile_sets[0].terrains[0].color = [2.0, 0.0, 0.0, 1.0];
    let err = bad_color.to_source().unwrap_err();
    assert!(
        matches!(err, Tileset3DError::InvalidAutoTileSet { set: 0, .. }),
        "expected InvalidAutoTileSet, got {err:?}"
    );
}

#[test]
fn tileset3d_loads_a_scene_tile_without_parts_and_waits_for_its_scene() {
    const SCENE: &str = "6f3a1f0e-2c4b-4d6e-8f10-555555555555";
    let source = format!(
        "[[tiles]]\nid = 0\nscene = \"{SCENE}\"\ndraw = false\n\
         [[tiles]]\nid = 1\nscene = \"{SCENE}\"\n{}\
         [[tiles]]\nid = 2\n{}",
        part(MESH),
        part(MESH),
    );
    let (result, dependencies) = load(&source);
    let tileset = result.unwrap();

    assert_eq!(dependencies, [vec![id(SCENE)], part_dependencies(MESH)].concat());
    let bare = tileset.tile_by_id(0).unwrap();
    assert!(bare.parts.is_empty());
    assert_eq!(bare.scene.map(|scene| scene.id()), Some(id(SCENE)));
    assert!(!bare.draw);
    let both = tileset.tile_by_id(1).unwrap();
    assert_eq!(both.scene.map(|scene| scene.id()), Some(id(SCENE)));
    assert!(both.draw, "a tile draws unless it says otherwise");
    assert_eq!(both.parts.len(), 1);
    let plain = tileset.tile_by_id(2).unwrap();
    assert_eq!(plain.scene, None);
    assert!(plain.draw);
}

#[test]
fn stored_tile3d_writes_scene_and_draw_only_when_they_are_set() {
    let plain: crate::StoredTileset3D = toml::from_str(&format!("[[tiles]]\nid = 0\n{}", part(MESH))).unwrap();
    let text = toml::to_string(&plain).unwrap();
    assert!(!text.contains("scene"), "{text}");
    assert!(!text.contains("draw"), "{text}");

    let mut scene_tile = plain.clone();
    scene_tile.tiles[0].scene = Some(id(MESH_B));
    scene_tile.tiles[0].draw = false;
    let text = toml::to_string(&scene_tile).unwrap();
    assert!(text.contains(&format!("scene = \"{MESH_B}\"")), "{text}");
    assert!(text.contains("draw = false"), "{text}");
    let back: crate::StoredTileset3D = toml::from_str(&text).unwrap();
    assert_eq!(back, scene_tile);
}
