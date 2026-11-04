use super::super::{
    material::{Authored, material_field, material_template, named_materials},
    scene::{Attached, WorldNode},
};
use super::fields;
use acacia_audio::AudioSurfaceMaterial;
use acacia_editor_rs::PropertyValue;

const ROOM: &str = "acacia.audio.AudioRoom";
const SURFACE: &str = "acacia.audio.AudioSurface";

fn holding(component: &str, path: &str, reference: &str) -> Attached {
    let value = PropertyValue::String {
        value: reference.to_owned(),
    };
    Attached {
        component: component.to_owned(),
        fields: fields([(path, value)]),
    }
}

fn node(name: &str, attached: Vec<Attached>) -> WorldNode {
    WorldNode {
        node: name.to_owned(),
        name: name.to_owned(),
        attached,
    }
}

#[test]
fn each_number_field_edits_its_own_value() {
    let mut material = Authored::default();
    let ids = [
        "material-occlusion",
        "material-obstruction",
        "material-absorption-low",
        "material-absorption-mid",
        "material-absorption-high",
    ];
    for (index, id) in ids.into_iter().enumerate() {
        *material.number(id).unwrap() = index as f64 + 1.0;
    }
    assert_eq!(material.transmission.occlusion, 1.0);
    assert_eq!(material.transmission.obstruction, 2.0);
    assert_eq!(material.absorption, [3.0, 4.0, 5.0]);
    assert!(material.number("material-name").is_none());
}

#[test]
fn a_new_material_passes_the_runtimes_check() {
    let material: AudioSurfaceMaterial = toml::from_str(&material_template("tile")).unwrap();
    assert_eq!(material.name, "tile");
    material.validate().unwrap();
}

#[test]
fn the_authored_form_reads_what_the_document_leaves_out() {
    let material: Authored = toml::from_str("name = \"brick\"\n").unwrap();
    assert_eq!(material.name, "brick");
    assert_eq!(material.absorption, [0.0; 3]);
    assert_eq!(material.transmission.occlusion, 0.0);
}

#[test]
fn a_material_goes_on_a_room_or_a_surface_and_nothing_else() {
    let room = holding(ROOM, "WallMaterial", "");
    let surface = holding(SURFACE, "Material", "");
    let source = holding("acacia.audio.AudioSource", "Event", "");
    assert_eq!(
        material_field(&[source.clone(), room]),
        Some((ROOM, "WallMaterial"))
    );
    assert_eq!(
        material_field(std::slice::from_ref(&surface)),
        Some((SURFACE, "Material"))
    );
    assert_eq!(material_field(&[source]), None);
}

#[test]
fn only_the_fields_that_name_a_material_are_listed() {
    let nodes = [
        node("hall", vec![holding(ROOM, "WallMaterial", "project://a")]),
        node("wall", vec![holding(SURFACE, "Material", "project://b")]),
        node("bare wall", vec![holding(SURFACE, "Material", "")]),
        node("other", vec![holding(ROOM, "Material", "project://c")]),
    ];
    assert_eq!(
        named_materials(&nodes),
        [("hall", "project://a"), ("wall", "project://b")]
    );
}
