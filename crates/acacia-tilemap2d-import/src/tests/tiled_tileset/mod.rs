use super::*;
use crate::tiled_object::{ObjectShape, PropertyValue};

#[test]
fn tsj_preserves_tileset_metadata_properties_and_collision() {
    let tileset = from_tsj_str(
        r#"{
            "version": "1.10",
            "name": "Terrain",
            "tilewidth": 16,
            "tileheight": 24,
            "tilecount": 6,
            "columns": 3,
            "spacing": 2,
            "margin": 1,
            "image": "images/terrain.png",
            "imagewidth": 48,
            "imageheight": 48,
            "properties": [
                {"name": "theme", "type": "string", "value": "forest"}
            ],
            "tiles": [{
                "id": 2,
                "class": "hazard",
                "properties": [
                    {"name": "damage", "type": "int", "value": 5},
                    {"name": "solid", "type": "bool", "value": true}
                ],
                "objectgroup": {"objects": [
                    {"id": 7, "x": 1, "y": 2, "width": 14, "height": 20},
                    {"id": 8, "x": 2, "y": 3,
                     "polygon": [{"x": 0, "y": 0}, {"x": 8, "y": 0}, {"x": 4, "y": 6}]}
                ]}
            }]
        }"#,
    )
    .expect("parse TSJ tileset");

    assert_eq!(tileset.name, "Terrain");
    assert_eq!([tileset.tile_width, tileset.tile_height], [16, 24]);
    assert_eq!([tileset.columns, tileset.tile_count], [3, 6]);
    assert_eq!([tileset.spacing, tileset.margin], [2, 1]);
    assert_eq!(tileset.image.source, "images/terrain.png");
    assert_eq!([tileset.image.width, tileset.image.height], [48, 48]);
    assert_eq!(
        tileset.properties.get("theme"),
        Some(&PropertyValue::String("forest".to_string()))
    );

    let tile = &tileset.tiles[0];
    assert_eq!(tile.class.as_deref(), Some("hazard"));
    assert_eq!(tile.properties.get("damage"), Some(&PropertyValue::Int(5)));
    assert_eq!(tile.properties.get("solid"), Some(&PropertyValue::Bool(true)));
    assert_eq!(tile.collision.len(), 2);
    assert_eq!(tile.collision[0].shape, ObjectShape::Rectangle);
    assert!(matches!(
        tile.collision[1].shape,
        ObjectShape::Polygon { ref points } if points.len() == 3
    ));
}

#[test]
fn tsx_preserves_tileset_metadata_properties_and_collision() {
    let tileset = from_tsx_str(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<tileset version="1.10" name="Dungeon" tilewidth="12" tileheight="18" tilecount="4" columns="2" spacing="3" margin="2">
  <properties><property name="theme" value="crypt"/></properties>
  <image source="../images/dungeon.png" width="24" height="36"/>
  <tile id="1" class="door">
    <properties>
      <property name="locked" type="bool" value="true"/>
      <property name="key_id" type="int" value="9"/>
    </properties>
    <objectgroup>
      <object id="3" x="1" y="2" width="10" height="14"/>
      <object id="4" x="2" y="3"><polyline points="0,0 5,6"/></object>
    </objectgroup>
  </tile>
</tileset>"#,
    )
    .expect("parse TSX tileset");

    assert_eq!(tileset.name, "Dungeon");
    assert_eq!([tileset.tile_width, tileset.tile_height], [12, 18]);
    assert_eq!([tileset.columns, tileset.tile_count], [2, 4]);
    assert_eq!([tileset.spacing, tileset.margin], [3, 2]);
    assert_eq!(tileset.image.source, "../images/dungeon.png");
    assert_eq!([tileset.image.width, tileset.image.height], [24, 36]);
    assert_eq!(
        tileset.properties.get("theme"),
        Some(&PropertyValue::String("crypt".to_string()))
    );

    let tile = &tileset.tiles[0];
    assert_eq!(tile.class.as_deref(), Some("door"));
    assert_eq!(tile.properties.get("locked"), Some(&PropertyValue::Bool(true)));
    assert_eq!(tile.properties.get("key_id"), Some(&PropertyValue::Int(9)));
    assert_eq!(tile.collision.len(), 2);
    assert_eq!(tile.collision[0].shape, ObjectShape::Rectangle);
    assert!(matches!(
        tile.collision[1].shape,
        ObjectShape::Polyline { ref points } if points == &vec![[0.0, 0.0], [5.0, 6.0]]
    ));
}

#[test]
fn image_collection_tilesets_are_rejected_clearly() {
    let tsj_error = from_tsj_str(
        r#"{
            "version": "1.10",
            "name": "Collection",
            "tilewidth": 16,
            "tileheight": 16,
            "tilecount": 1,
            "columns": 0,
            "tiles": [{"id": 0, "image": "grass.png", "imagewidth": 16, "imageheight": 16}]
        }"#,
    )
    .expect_err("TSJ image collection should fail");
    assert!(tsj_error.to_string().contains("image-collection tilesets"));

    let tsx_error = from_tsx_str(
        r#"<tileset version="1.10" name="Collection" tilewidth="16" tileheight="16" tilecount="1" columns="0">
            <tile id="0"><image source="grass.png" width="16" height="16"/></tile>
        </tileset>"#,
    )
    .expect_err("TSX image collection should fail");
    assert!(tsx_error.to_string().contains("image-collection tilesets"));
}

#[test]
fn malformed_tileset_metadata_reports_the_invalid_field() {
    let tsj_error = from_tsj_str(r#"{"version":"1.10","name":"Bad","tileheight":16,"image":"bad.png"}"#)
        .expect_err("missing TSJ tilewidth should fail");
    assert!(
        matches!(&tsj_error, TiledParseError::MissingField(field) if field == "tilewidth"),
        "{tsj_error}"
    );

    let tsx_error = from_tsx_str(
        r#"<tileset version="1.10" name="Bad" tilewidth="wide" tileheight="16">
            <image source="bad.png" width="16" height="16"/>
        </tileset>"#,
    )
    .expect_err("invalid TSX tilewidth should fail");
    assert!(
        matches!(
            &tsx_error,
            TiledParseError::InvalidValue { field, value }
                if field == "tileset.tilewidth" && value == "wide"
        ),
        "{tsx_error}"
    );
}

#[test]
fn standalone_tilesets_require_supported_version() {
    let missing = from_tsj_str(r#"{"name":"Bad","tilewidth":16,"tileheight":16,"image":"bad.png"}"#).unwrap_err();
    assert!(
        matches!(&missing, TiledParseError::MissingField(field) if field == "tileset.version"),
        "{missing}"
    );

    let unsupported = from_tsx_str(
        r#"<tileset version="999.0" name="Bad" tilewidth="16" tileheight="16"><image source="bad.png"/></tileset>"#,
    )
    .unwrap_err();
    assert!(
        matches!(
            &unsupported,
            TiledParseError::InvalidValue { field, value }
                if field == "tileset.version" && value == "999.0"
        ),
        "{unsupported}"
    );
}

#[test]
fn cells_that_fit_and_validate_rects_fit_enforce_margins_and_pitch() {
    assert_eq!(cells_that_fit(40, 16, 2, 4), 1);

    let tileset = TiledTileset {
        name: "Grid".to_string(),
        tile_width: 16,
        tile_height: 16,
        tile_count: 2,
        columns: 2,
        spacing: 0,
        margin: 0,
        image: TilesetImage {
            source: "grid.png".to_string(),
            width: 32,
            height: 16,
        },
        tiles: Vec::new(),
        properties: BTreeMap::new(),
        transformations: AutoTileTransforms::default(),
        wang_sets: Vec::new(),
    };
    validate_rects_fit(&tileset, 32, 16).expect("exact 2-column fit passes");
    validate_rects_fit(&tileset, 31, 16).expect_err("1px too narrow must fail");
}

#[test]
fn tsx_skips_preceding_empty_non_tileset_elements() {
    let ts = from_tsx_str(concat!(
        r#"<?xml version="1.0"?><ignored/>"#,
        r#"<tileset version="1.10" name="AfterNote" tilewidth="16" tileheight="16" tilecount="1" columns="1">"#,
        r#"<image source="a.png" width="16" height="16"/></tileset>"#,
    ))
    .expect("preceding empty tag must be skipped before <tileset>");
    assert_eq!(ts.name, "AfterNote");
}

#[test]
fn tsx_and_tsj_parse_wang_sets_transformations_and_tile_probability() {
    let tsx = from_tsx_str(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<tileset version="1.10" name="Biomes" tilewidth="16" tileheight="16" tilecount="4" columns="2">
  <transformations hflip="1" vflip="0" rotate="1" preferuntransformed="1"/>
  <image source="biomes.png" width="32" height="32"/>
  <tile id="1" probability="2.5"/>
  <wangsets>
    <wangset name="GrassDirt" type="corner" tile="-1">
      <wangcolor name="Dirt" color="#8b5a2b" tile="-1" probability="1"/>
      <wangcolor name="Grass" color="#00ff00" tile="-1" probability="1"/>
      <wangtile tileid="0" wangid="0,1,0,2,0,1,0,2"/>
      <wangtile tileid="1" wangid="0,2,0,2,0,2,0,2"/>
    </wangset>
    <wangset name="Roads" type="edge" tile="-1">
      <wangcolor name="Road" color="#808080" tile="-1" probability="1"/>
      <wangtile tileid="2" wangid="1,0,1,0,0,0,0,0"/>
    </wangset>
    <wangset name="Mixed" type="mixed" tile="-1">
      <wangcolor name="Wall" color="#404050" tile="-1" probability="1"/>
      <wangtile tileid="3" wangid="1,1,1,0,0,0,0,0"/>
    </wangset>
  </wangsets>
</tileset>"##,
    )
    .expect("parse TSX with wangsets");

    let tsj = from_tsj_str(
        r##"{
            "version": "1.10",
            "name": "Biomes",
            "tilewidth": 16,
            "tileheight": 16,
            "tilecount": 4,
            "columns": 2,
            "transformations": {
                "hflip": true,
                "vflip": false,
                "rotate": true,
                "preferuntransformed": true
            },
            "image": "biomes.png",
            "imagewidth": 32,
            "imageheight": 32,
            "tiles": [{ "id": 1, "probability": 2.5 }],
            "wangsets": [
                {
                    "name": "GrassDirt",
                    "type": "corner",
                    "tile": -1,
                    "colors": [
                        { "name": "Dirt", "color": "#8b5a2b", "tile": -1, "probability": 1 },
                        { "name": "Grass", "color": "#00ff00", "tile": -1, "probability": 1 }
                    ],
                    "wangtiles": [
                        { "tileid": 0, "wangid": [0, 1, 0, 2, 0, 1, 0, 2] },
                        { "tileid": 1, "wangid": [0, 2, 0, 2, 0, 2, 0, 2] }
                    ]
                },
                {
                    "name": "Roads",
                    "type": "edge",
                    "tile": -1,
                    "colors": [
                        { "name": "Road", "color": "#808080", "tile": -1, "probability": 1 }
                    ],
                    "wangtiles": [
                        { "tileid": 2, "wangid": [1, 0, 1, 0, 0, 0, 0, 0] }
                    ]
                },
                {
                    "name": "Mixed",
                    "type": "mixed",
                    "tile": -1,
                    "colors": [
                        { "name": "Wall", "color": "#404050", "tile": -1, "probability": 1 }
                    ],
                    "wangtiles": [
                        { "tileid": 3, "wangid": [1, 1, 1, 0, 0, 0, 0, 0] }
                    ]
                }
            ]
        }"##,
    )
    .expect("parse TSJ with wangsets");

    assert_eq!(tsx, tsj);
    assert!(tsx.transformations.flip_horizontal);
    assert!(!tsx.transformations.flip_vertical);
    assert!(tsx.transformations.rotate);
    assert!(tsx.transformations.prefer_untransformed);
    assert_eq!(tsx.tiles[0].probability, 2.5);
    assert_eq!(tsx.wang_sets.len(), 3);
    assert_eq!(tsx.wang_sets[0].mode, AutoTileMode::Corners);
    assert_eq!(tsx.wang_sets[1].mode, AutoTileMode::Sides);
    assert_eq!(tsx.wang_sets[2].mode, AutoTileMode::CornersAndSides);
    assert_eq!(tsx.wang_sets[0].colors[1].color, Color32::new(0, 255, 0, 255));
    assert_eq!(tsx.wang_sets[0].tiles[0].wang_id, [0, 1, 0, 2, 0, 1, 0, 2]);
}
