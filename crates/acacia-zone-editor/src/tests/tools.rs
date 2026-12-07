use super::*;

#[test]
fn parse_zone_shape_3d_reads_sphere_radius() {
    let mut fields = serde_json::Map::new();
    fields.insert("Shape".into(), json!("Sphere"));
    fields.insert("Radius".into(), json!(3.25));
    assert_eq!(parse_zone_shape_3d(&fields), ZoneShape3D::Sphere { radius: 3.25 });
}
