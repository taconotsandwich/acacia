use crate::tiled_map::*;

#[test]
fn tmj_external_tileset_ref_recorded_not_resolved() {
    let json = r#"{
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4,
        "height": 4,
        "tilewidth": 16,
        "tileheight": 16,
        "infinite": false,
        "tilesets": [{"firstgid": 1, "source": "terrain.tsj"}],
        "layers": []
    }"#;
    let map = from_tmj_str(json).unwrap();
    assert_eq!(map.tilesets.len(), 1);
    let TilesetRef::External { first_gid, source } = &map.tilesets[0] else {
        panic!("expected external tileset");
    };
    assert_eq!(*first_gid, 1);
    assert_eq!(source, "terrain.tsj");
}

#[test]
fn tmx_embedded_tileset_with_image_and_per_tile_collision() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<tileset firstgid="1" name="Terrain" tilewidth="16" tileheight="16" tilecount="4" columns="2">
    <image source="terrain.png" width="32" height="32"/>
    <tile id="0">
        <objectgroup draworder="index">
            <object id="1" x="0" y="0" width="16" height="16"/>
        </objectgroup>
    </tile>
</tileset>
<layer id="1" name="Ground" width="4" height="4">
    <data encoding="csv">1,1,1,1,1,0,0,1,1,0,0,1,1,1,1,1</data>
</layer>
</map>"#;
    let map = from_tmx_str(xml).unwrap();
    assert_eq!(map.tilesets.len(), 1);
    let TilesetRef::Embedded { first_gid, tileset } = &map.tilesets[0] else {
        panic!("expected embedded tileset");
    };
    assert_eq!(*first_gid, 1);
    assert_eq!(tileset.image.source, "terrain.png");
    assert_eq!(tileset.tile_count, 4);
    assert_eq!(tileset.columns, 2);
    assert_eq!(tileset.tiles.len(), 1);
    assert_eq!(tileset.tiles[0].collision.len(), 1);
    assert_eq!(tileset.tiles[0].collision[0].shape, ObjectShape::Rectangle);
}

#[test]
fn tmx_tileset_derives_tile_count_from_image_when_missing() {
    // 320x200 image, 16x16 tiles: 20 columns, 12 full rows = 240 tiles.
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0" orientation="orthogonal" renderorder="right-down"
 width="1" height="1" tilewidth="16" tileheight="16" infinite="0">
<tileset firstgid="1" name="Mob" tilewidth="16" tileheight="16">
    <image source="mob.png" width="320" height="200"/>
</tileset>
<layer id="1" name="Ground" width="1" height="1">
    <data encoding="csv">1</data>
</layer>
</map>"#;
    let map = from_tmx_str(xml).unwrap();
    let TilesetRef::Embedded { tileset, .. } = &map.tilesets[0] else {
        panic!("expected embedded tileset");
    };
    assert_eq!(tileset.columns, 20, "320 / 16 = 20 columns");
    assert_eq!(
        tileset.tile_count, 240,
        "20 * (200 / 16) = 20 * 12 = 240 tiles"
    );
}
