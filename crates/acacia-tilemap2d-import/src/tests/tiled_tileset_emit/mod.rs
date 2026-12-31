use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_tilemap::Tileset2DLoader;
use acacia_tilemap_core::{AutoTileMode, AutoTileTransforms};
use tracing::field::{Field, Visit};
use tracing::{Event, Id, Metadata, Subscriber};

use crate::tiled_tileset::{TiledTileset, TilesetImage, from_tsx_str};

use super::{TiledTilesetAssetScope, build_stored_tileset, slice_tileset_into_emissions};

#[derive(Default)]
struct CaptureWarnings(Arc<Mutex<Vec<String>>>);

struct MessageVisitor(String);

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_string();
        }
    }
}

impl Subscriber for CaptureWarnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= tracing::Level::WARN
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _span: &Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = MessageVisitor(String::new());
        event.record(&mut visitor);
        self.0.lock().unwrap().push(visitor.0);
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

#[test]
fn slice_tileset_into_emissions_places_second_row_using_margin_plus_pitch() {
    let tileset = TiledTileset {
        name: "Grid".to_string(),
        tile_width: 16,
        tile_height: 16,
        tile_count: 4,
        columns: 2,
        spacing: 2,
        margin: 4,
        image: TilesetImage {
            source: "grid.png".to_string(),
            width: 44,
            height: 44,
        },
        tiles: Vec::new(),
        properties: BTreeMap::new(),
        transformations: AutoTileTransforms::default(),
        wang_sets: Vec::new(),
    };

    let emissions = slice_tileset_into_emissions(&tileset, &TiledTilesetAssetScope::standalone());
    assert_eq!(emissions.len(), 4);
    assert_eq!(emissions[2].rect.min().y, 22.0);
    assert_eq!(emissions[2].rect.max().y, 38.0);
}

#[test]
fn wang_sets_emit_canonical_peering_order_weights_and_load_into_tileset2d() {
    let tileset = from_tsx_str(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<tileset version="1.10" name="Mapped" tilewidth="16" tileheight="16" tilecount="3" columns="3">
  <transformations hflip="1" rotate="1"/>
  <image source="mapped.png" width="48" height="16"/>
  <tile id="1" probability="3.0"/>
  <wangsets>
    <wangset name="Corners" type="corner" tile="-1">
      <wangcolor name="Dirt" color="#804020" tile="-1" probability="1"/>
      <wangcolor name="Grass" color="#00ff00" tile="-1" probability="1"/>
      <wangtile tileid="0" wangid="0,1,0,2,0,1,0,2"/>
    </wangset>
    <wangset name="Edges" type="edge" tile="-1">
      <wangcolor name="Road" color="#ffffff" tile="-1" probability="1"/>
      <wangtile tileid="1" wangid="1,0,0,0,0,0,1,0"/>
    </wangset>
  </wangsets>
</tileset>"##,
    )
    .expect("parse TSX");

    let stored = build_stored_tileset(&tileset, AssetId::new(), None);
    assert_eq!(stored.auto_tile_sets.len(), 2);
    assert_eq!(stored.auto_tile_sets[0].mode, AutoTileMode::Corners);
    assert!(stored.auto_tile_sets[0].transforms.flip_horizontal);
    assert!(stored.auto_tile_sets[0].transforms.rotate);
    assert_eq!(stored.auto_tile_sets[1].mode, AutoTileMode::Sides);

    // Tile 0: Tiled wangid [Top=0, TR=1(Dirt), R=0, BR=2(Grass), B=0, BL=1(Dirt), L=0, TL=2(Grass)]
    // Acacia [E, N, W, S, NE, NW, SW, SE] = [-1, -1, -1, -1, 0, 1, 0, 1]
    let t0 = stored.tiles[0].auto_tile.as_ref().expect("tile 0 auto_tile");
    assert_eq!(t0.set, 0);
    assert_eq!(t0.terrain, None);
    assert_eq!(t0.peering, vec![-1, -1, -1, -1, 0, 1, 0, 1]);
    assert_eq!(t0.weight, 1.0);

    // Tile 1: Tiled wangid [Top=1(Road), TR=0, R=0, BR=0, B=0, BL=0, L=1(Road), TL=0]
    // Acacia [E, N, W, S, NE, NW, SW, SE] = [-1, 0, 0, -1, -1, -1, -1, -1]
    let t1 = stored.tiles[1].auto_tile.as_ref().expect("tile 1 auto_tile");
    assert_eq!(t1.set, 1);
    assert_eq!(t1.peering, vec![-1, 0, 0, -1, -1, -1, -1, -1]);
    assert_eq!(t1.weight, 3.0);
    assert!(stored.tiles[2].auto_tile.is_none());

    let encoded = acacia_binary::binary_value::encode(&acacia_binary::to_value(&stored).unwrap()).unwrap();
    let loaded = Tileset2DLoader
        .load(&encoded, &mut LoadContext::new(AssetId::new()))
        .expect("emitted Tileset2D with Wang sets must pass runtime loader validation");
    assert_eq!(
        acacia_tilemap::engine::tilemap2d::tileset_2d_auto_tile_sets(&loaded).len(),
        2
    );
}

#[test]
fn duplicate_wang_set_assignment_keeps_first_and_warns_with_tile_id_and_both_set_names() {
    let tileset = from_tsx_str(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<tileset version="1.10" name="Overlap" tilewidth="16" tileheight="16" tilecount="2" columns="2">
  <image source="overlap.png" width="32" height="16"/>
  <wangsets>
    <wangset name="GroundSet" type="corner" tile="-1">
      <wangcolor name="Dirt" color="#804020" tile="-1" probability="1"/>
      <wangtile tileid="1" wangid="0,1,0,1,0,1,0,1"/>
    </wangset>
    <wangset name="RoadSet" type="edge" tile="-1">
      <wangcolor name="Road" color="#808080" tile="-1" probability="1"/>
      <wangtile tileid="1" wangid="1,0,1,0,1,0,1,0"/>
    </wangset>
  </wangsets>
</tileset>"##,
    )
    .expect("parse TSX");

    let messages = Arc::new(Mutex::new(Vec::new()));
    let subscriber = CaptureWarnings(Arc::clone(&messages));
    let stored = acacia_tracing_test_support::with_subscriber(subscriber, || {
        build_stored_tileset(&tileset, AssetId::new(), None)
    });

    assert_eq!(stored.tiles[1].auto_tile.as_ref().expect("kept first set").set, 0);
    let captured = messages.lock().unwrap();
    assert!(
        captured
            .iter()
            .any(|msg| msg.contains('1') && msg.contains("GroundSet") && msg.contains("RoadSet")),
        "expected warning naming tile id 1, GroundSet, and RoadSet; got: {captured:?}"
    );
}
