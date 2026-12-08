use crate::tiled_map::*;

#[test]
fn object_layer_with_each_shape_variant() {
    let json = r#"{
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 8,
        "height": 8,
        "tilewidth": 16,
        "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [{
            "type": "objectgroup",
            "id": 2,
            "name": "Shapes",
            "objects": [
                {"id": 1, "name": "rect", "x": 0, "y": 0, "width": 16, "height": 16},
                {"id": 2, "name": "ellipse", "x": 0, "y": 0, "ellipse": true},
                {"id": 3, "name": "pt", "x": 0, "y": 0, "point": true},
                {"id": 4, "name": "poly", "x": 0, "y": 0, "polygon": [{"x":0,"y":0},{"x":10,"y":0},{"x":5,"y":10}]},
                {"id": 5, "name": "line", "x": 0, "y": 0, "polyline": [{"x":0,"y":0},{"x":20,"y":0}]},
                {"id": 6, "name": "tile_obj", "x": 0, "y": 0, "gid": 42}
            ]
        }]
    }"#;
    let map = from_tmj_str(json).unwrap();
    let Layer::Object(ref ol) = map.layers[0] else {
        panic!("expected object layer");
    };
    assert_eq!(ol.objects[0].shape, ObjectShape::Rectangle);
    assert_eq!(ol.objects[1].shape, ObjectShape::Ellipse);
    assert_eq!(ol.objects[2].shape, ObjectShape::Point);
    assert_eq!(
        ol.objects[3].shape,
        ObjectShape::Polygon {
            points: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]]
        }
    );
    assert_eq!(
        ol.objects[4].shape,
        ObjectShape::Polyline {
            points: vec![[0.0, 0.0], [20.0, 0.0]]
        }
    );
    assert_eq!(ol.objects[5].shape, ObjectShape::Tile { gid: 42 });
}

#[test]
fn object_layer_tmx_all_shapes() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="8" height="8" tilewidth="16" tileheight="16" infinite="0">
<objectgroup id="2" name="Shapes">
    <object id="1" name="rect" x="0" y="0" width="16" height="16"/>
    <object id="2" name="ellipse" x="0" y="0">
        <ellipse/>
    </object>
    <object id="3" name="pt" x="0" y="0">
        <point/>
    </object>
    <object id="4" name="poly" x="0" y="0">
        <polygon points="0,0 10,0 5,10"/>
    </object>
    <object id="5" name="line" x="0" y="0">
        <polyline points="0,0 20,0"/>
    </object>
    <object id="6" name="tile_obj" x="0" y="0" gid="42"/>
</objectgroup>
</map>"#;
    let map = from_tmx_str(xml).unwrap();
    let Layer::Object(ref ol) = map.layers[0] else {
        panic!("expected object layer");
    };
    assert_eq!(ol.objects[0].shape, ObjectShape::Rectangle);
    assert_eq!(ol.objects[1].shape, ObjectShape::Ellipse);
    assert_eq!(ol.objects[2].shape, ObjectShape::Point);
    assert_eq!(
        ol.objects[3].shape,
        ObjectShape::Polygon {
            points: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]]
        }
    );
    assert_eq!(
        ol.objects[4].shape,
        ObjectShape::Polyline {
            points: vec![[0.0, 0.0], [20.0, 0.0]]
        }
    );
    assert_eq!(ol.objects[5].shape, ObjectShape::Tile { gid: 42 });
}

#[test]
fn custom_properties_round_trip_all_types() {
    let json = r##"{
        "version": "1.10", "tiledversion": "1.10.0",
        "orientation": "orthogonal",
        "renderorder": "right-down",
        "width": 4, "height": 4,
        "tilewidth": 16, "tileheight": 16,
        "infinite": false,
        "tilesets": [],
        "layers": [],
        "properties": [
            {"name": "my_string", "type": "string", "value": "hello"},
            {"name": "my_int",    "type": "int",    "value": 42},
            {"name": "my_float",  "type": "float",  "value": 3.14},
            {"name": "my_bool",   "type": "bool",   "value": true},
            {"name": "my_file",   "type": "file",   "value": "assets/map.png"},
            {"name": "my_color",  "type": "color",  "value": "#ff112233"},
            {"name": "my_obj",    "type": "object", "value": 7}
        ]
    }"##;
    let map = from_tmj_str(json).unwrap();
    assert_eq!(map.properties["my_string"], PropertyValue::String("hello".to_string()));
    assert_eq!(map.properties["my_int"], PropertyValue::Int(42));
    let PropertyValue::Float(f) = map.properties["my_float"] else {
        panic!("expected float");
    };
    let expected = "3.14".parse::<f64>().expect("valid Tiled float");
    assert!((f - expected).abs() < 1e-6);
    assert_eq!(map.properties["my_bool"], PropertyValue::Bool(true));
    assert_eq!(
        map.properties["my_file"],
        PropertyValue::File("assets/map.png".to_string())
    );
    assert_eq!(
        map.properties["my_color"],
        PropertyValue::Color("#ff112233".to_string())
    );
    assert_eq!(map.properties["my_obj"], PropertyValue::Object(7));
}

#[test]
fn custom_properties_round_trip_all_types_tmx() {
    let xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.10.0" orientation="orthogonal" renderorder="right-down"
 width="4" height="4" tilewidth="16" tileheight="16" infinite="0">
<properties>
    <property name="my_string" type="string" value="hello"/>
    <property name="my_int"    type="int"    value="42"/>
    <property name="my_float"  type="float"  value="3.14"/>
    <property name="my_bool"   type="bool"   value="true"/>
    <property name="my_file"   type="file"   value="assets/map.png"/>
    <property name="my_color"  type="color"  value="#ff112233"/>
    <property name="my_obj"    type="object" value="7"/>
</properties>
</map>"##;
    let map = from_tmx_str(xml).unwrap();
    assert_eq!(map.properties["my_string"], PropertyValue::String("hello".to_string()));
    assert_eq!(map.properties["my_int"], PropertyValue::Int(42));
    let PropertyValue::Float(f) = map.properties["my_float"] else {
        panic!("expected float");
    };
    let expected = "3.14".parse::<f64>().expect("valid Tiled float");
    assert!((f - expected).abs() < 1e-6);
    assert_eq!(map.properties["my_bool"], PropertyValue::Bool(true));
    assert_eq!(
        map.properties["my_file"],
        PropertyValue::File("assets/map.png".to_string())
    );
    assert_eq!(
        map.properties["my_color"],
        PropertyValue::Color("#ff112233".to_string())
    );
    assert_eq!(map.properties["my_obj"], PropertyValue::Object(7));
}

#[test]
fn parse_tmx_handles_object_layer_properties_empty_x_skipped_tags_trailing_and_eof() {
    let xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" orientation="orthogonal" width="1" height="1" tilewidth="16" tileheight="16">
  <objectgroup id="1" name="Objs">
    <properties>
      <property name="kind" value="trigger"/>
    </properties>
    <object id="1" x="12.5" y="4"/>
    <object id="2" x="1" y="2"><unknown><nested/></unknown></object>
    <object id="3" x="9" y="0"/>
  </objectgroup>
</map>
<imagelayer id="9" name="ignored"/>"##;

    let map = from_tmx_str(xml).expect("trailing element after </map> and skipped unknown subtrees must succeed");
    let Layer::Object(group) = &map.layers[0] else {
        panic!("expected object group");
    };
    assert_eq!(
        group.properties.get("kind"),
        Some(&PropertyValue::String("trigger".to_string()))
    );
    assert_eq!(group.objects.len(), 3);
    assert_eq!(group.objects[0].x, 12.5);
    assert_eq!(group.objects[2].id, 3);

    let truncated = concat!(
        r#"<map version="1.10" orientation="orthogonal" width="1" height="1" tilewidth="16" tileheight="16">"#,
        r#"<objectgroup id="1" name="T"><object id="4" x="2" y="3"><ellipse/>"#,
    );
    let partial = from_tmx_str(truncated).expect("truncated <object> stops cleanly at EOF");
    let Layer::Object(partial_group) = &partial.layers[0] else {
        panic!("expected object group");
    };
    assert_eq!(partial_group.objects.len(), 1);
}
