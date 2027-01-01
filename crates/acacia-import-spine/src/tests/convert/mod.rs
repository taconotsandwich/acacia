use acacia_core::engine::ToScript;
use std::collections::BTreeMap;

use acacia_animation_core::TagPayload;
use acacia_animation_core::engine::animation_tag_payload;
use acacia_animation2d::skeleton::{Attachment2D, SkinEntryKey, VertexVertices2D};
use acacia_animation2d::tracks::{CurveSegment2D, Timeline2D};
use acacia_core::AssetId;
use glam::Vec2;

use crate::atlas::parse_spine_atlas;
use crate::json::parse_spine_json;

use super::*;

#[test]
fn converts_linked_mesh_rotated_atlas_uvs_bezier_radians_draw_order_and_events() {
    let atlas_text = r#"
sheet.png
size: 100, 100
base_mesh
  bounds: 0, 0, 50, 50
  rotate: 0
armor_mesh
  bounds: 50, 0, 20, 40
  rotate: 90
"#;
    let atlas = parse_spine_atlas(atlas_text).unwrap();

    let json = r#"{
      "skeleton": { "spine": "4.2.33" },
      "bones": [
        { "name": "root" },
        { "name": "arm", "parent": "root", "rotation": 90, "length": 100 }
      ],
      "slots": [
        { "name": "back", "bone": "root" },
        { "name": "mid", "bone": "arm", "attachment": "chest" },
        { "name": "front", "bone": "root" }
      ],
      "skins": [
        {
          "name": "default",
          "attachments": {
            "mid": {
              "chest": {
                "type": "mesh",
                "path": "base_mesh",
                "uvs": [0.0, 0.0, 1.0, 0.0, 0.5, 1.0],
                "vertices": [2, 0, 10.0, 0.0, 0.25, 1, 20.0, 4.0, 0.75, 1, 0, 0.0, 0.0, 1.0, 1, 1, 0.0, 10.0, 1.0],
                "triangles": [0, 1, 2],
                "hull": 3
              }
            }
          }
        },
        {
          "name": "gold",
          "attachments": {
            "mid": {
              "chest": {
                "type": "linkedmesh",
                "skin": "default",
                "parent": "chest",
                "path": "armor_mesh",
                "timelines": true
              }
            }
          }
        }
      ],
      "events": {
        "slash": { "int": 3, "string": "heavy" }
      },
      "animations": {
        "attack": {
          "bones": {
            "arm": {
              "rotate": [
                { "time": 0.0, "value": 0.0, "curve": [0.25, 45.0, 0.75, 135.0] },
                { "time": 1.0, "value": 180.0 }
              ]
            }
          },
          "attachments": {
            "default": {
              "mid": {
                "chest": {
                  "deform": [
                    { "time": 0.0, "offset": 2, "vertices": [10.0, -20.0] }
                  ]
                }
              }
            }
          },
          "drawOrder": [
            { "time": 0.5, "offsets": [{ "slot": "back", "offset": 2 }] }
          ],
          "events": [
            { "time": 0.4, "name": "slash" }
          ]
        }
      }
    }"#;

    let data = parse_spine_json(json).unwrap();
    let base_sprite = AssetId::new();
    let armor_sprite = AssetId::new();
    let skel_id = AssetId::new();
    let gold_skin_id = AssetId::new();
    let attack_clip_id = AssetId::new();
    let skin_ids = BTreeMap::from([("gold".to_owned(), gold_skin_id)]);
    let clip_ids = BTreeMap::from([("attack".to_owned(), attack_clip_id)]);
    let resolve_sprite = |name: &str| match name {
        "base_mesh" => Some(base_sprite),
        "armor_mesh" => Some(armor_sprite),
        _ => None,
    };
    let ctx = SpineConvertContext {
        skeleton_name: "knight".to_owned(),
        skeleton_id: skel_id,
        scale: 0.01,
        skin_ids: &skin_ids,
        clip_ids: &clip_ids,
        resolve_sprite: &resolve_sprite,
    };

    let converted = convert_spine_data(&data, Some(&atlas), &ctx).expect("conversion must succeed");
    let runtime_skel = acacia_animation2d::engine::skeleton_from_stored(converted.skeleton.clone()).unwrap();
    let bones = acacia_animation2d::engine::skeleton_bones(&runtime_skel);
    assert!((bones[1].setup.trs.rotation - core::f32::consts::FRAC_PI_2).abs() < 1e-5);
    assert!((bones[1].length - 1.0).abs() < 1e-5);
    assert_eq!(
        acacia_animation2d::engine::skeleton_named_skin(&runtime_skel, "gold"),
        Some(gold_skin_id)
    );
    assert_eq!(
        acacia_animation2d::engine::skeleton_named_clip(&runtime_skel, "attack"),
        Some(attack_clip_id)
    );

    // Verify linked mesh inherited parent geometry and remapped UVs to rotated region.
    assert_eq!(converted.skins.len(), 1);
    let gold = &converted.skins[0];
    let _ = acacia_animation2d::engine::skin_from_stored(gold, None).unwrap();
    let Attachment2D::Mesh(mesh) = &gold.entries[0].attachment else {
        panic!("expected resolved Mesh attachment");
    };
    assert_eq!(mesh.sprite, armor_sprite);
    assert_eq!(
        mesh.parent_mesh,
        Some(SkinEntryKey {
            slot: 1,
            name: "chest".to_owned()
        })
    );
    assert!(mesh.deform_inherit);
    assert_eq!(mesh.hull_vertex_count, 3);
    // Vertex 0 weighted bind_positions must be sorted strongest-first (bone 1 before bone 0).
    let VertexVertices2D::Weighted {
        influences,
        bind_positions,
    } = &mesh.vertices
    else {
        panic!("expected weighted vertices");
    };
    assert_eq!(influences.vertex(0).unwrap()[0].joint, 1);
    assert!((bind_positions[0].to_glam() - Vec2::new(0.20, 0.04)).length() < 1e-5);
    // `SkeletonRenderer` remaps `mesh.uvs` through `Sprite.rect` (`[0.5, 0.0, 0.9, 0.2]`),
    // so after remapping, local UV `(0, 0)` on rotated-90 `armor_mesh` must hit `(0.9, 0.0)`.
    let remapped_uv0 = Vec2::new(0.5 + mesh.uvs[0].x * 0.4, 0.0 + mesh.uvs[0].y * 0.2);
    assert_eq!(remapped_uv0, Vec2::new(0.9, 0.0));

    // Verify rotation Bezier handles converted to radians, draw order shifted, and event tag populated.
    let stored_clip = &converted.clips[0];
    let clip = acacia_animation2d::engine::clip_2d_from_stored(stored_clip.clone()).unwrap();
    assert!((acacia_animation2d::engine::clip_2d_duration(&clip) - 1.0).abs() < 1e-5);
    let rot_tl = stored_clip
        .timelines
        .iter()
        .find_map(|t| match t {
            Timeline2D::BoneRotate { curve, .. } => Some(curve),
            _ => None,
        })
        .unwrap();
    let CurveSegment2D::Bezier([[cx1, cy1, cx2, cy2]]) = rot_tl.keys()[0].curve else {
        panic!("expected Bezier curve");
    };
    assert!((cx1 - 0.25).abs() < 1e-5 && (cx2 - 0.75).abs() < 1e-5);
    assert!((cy1 - core::f32::consts::FRAC_PI_4).abs() < 1e-5);
    assert!((cy2 - 3.0 * core::f32::consts::FRAC_PI_4).abs() < 1e-5);

    let draw_tl = stored_clip
        .timelines
        .iter()
        .find_map(|t| match t {
            Timeline2D::DrawOrder { curve } => Some(curve),
            _ => None,
        })
        .unwrap();
    assert_eq!(draw_tl.values()[0], Some(vec![1, 2, 0]));

    assert_eq!(stored_clip.tags.len(), 1);
    assert_eq!(stored_clip.tags[0].name, "slash");
    assert!(matches!(
        animation_tag_payload(&stored_clip.tags[0]),
        TagPayload::Map(_)
    ));
}

#[test]
fn rejects_unresolved_linked_mesh_parent() {
    let json = r#"{
      "skeleton": { "spine": "4.2.0" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "s", "bone": "root" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "s": {
            "orphan": { "type": "linkedmesh", "parent": "missing", "path": "x" }
          }
        }
      }]
    }"#;
    let data = parse_spine_json(json).unwrap();
    let sprite = AssetId::new();
    let empty = BTreeMap::new();
    let resolve = |_: &str| Some(sprite);
    let ctx = SpineConvertContext {
        skeleton_name: "bad".to_owned(),
        skeleton_id: AssetId::new(),
        scale: 1.0,
        skin_ids: &empty,
        clip_ids: &empty,
        resolve_sprite: &resolve,
    };
    assert!(matches!(
        convert_spine_data(&data, None, &ctx),
        Err(SpineConvertError::UnresolvedLinkedMesh { .. })
    ));
}

#[test]
fn rotated_and_trimmed_region_attachment_emits_trimmed_quad_with_rotated_uvs() {
    let atlas_text = r#"
sheet.png
size: 100, 100
blade
  bounds: 50, 0, 20, 40
  offsets: 2, 4, 24, 48
  rotate: 90
"#;
    let atlas = parse_spine_atlas(atlas_text).unwrap();
    let json = r#"{
      "skeleton": { "spine": "4.2.33" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "s", "bone": "root", "attachment": "blade" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "s": {
            "blade": { "type": "region", "path": "blade", "width": 24, "height": 48 }
          }
        }
      }]
    }"#;
    let data = parse_spine_json(json).unwrap();
    let sprite = AssetId::new();
    let empty = BTreeMap::new();
    let resolve = |name: &str| (name == "blade").then_some(sprite);
    let ctx = SpineConvertContext {
        skeleton_name: "sword".to_owned(),
        skeleton_id: AssetId::new(),
        scale: 1.0,
        skin_ids: &empty,
        clip_ids: &empty,
        resolve_sprite: &resolve,
    };

    let converted = convert_spine_data(&data, Some(&atlas), &ctx).unwrap();
    let Attachment2D::Mesh(mesh) = &converted.skeleton.default_skin.entries[0].attachment else {
        panic!(
            "rotated/trimmed atlas region must emit a 4-corner MeshAttachment2D, got {:?}",
            converted.skeleton.default_skin.entries[0].attachment
        );
    };
    let VertexVertices2D::Local(corners) = &mesh.vertices else {
        panic!("expected unweighted local quad corners");
    };
    // Original 24x48 centered at [-12..12] x [-24..24]; trimmed 20x40 at offset (2, 4)
    // spans [-10..10] x [-20..20] in [BL, BR, TR, TL] order.
    assert_eq!(
        corners.as_slice(),
        &[
            Vec2::new(-10.0, -20.0),
            Vec2::new(10.0, -20.0),
            Vec2::new(10.0, 20.0),
            Vec2::new(-10.0, 20.0),
        ]
        .to_script()
    );
    // Packed region bounds on 100x100 sheet: x=50, y=0, packed_w=40, packed_h=20 -> [0.5, 0.0, 0.9, 0.2].
    // After renderer `remap_uvs_into`, [BL, BR, TR, TL] must equal [(0.5,0.0), (0.5,0.2), (0.9,0.2), (0.9,0.0)].
    let remapped: Vec<Vec2> = mesh
        .uvs
        .iter()
        .map(|uv| Vec2::new(0.5 + uv.x * 0.4, 0.0 + uv.y * 0.2))
        .collect();
    assert_eq!(
        remapped,
        vec![
            Vec2::new(0.5, 0.0),
            Vec2::new(0.5, 0.2),
            Vec2::new(0.9, 0.2),
            Vec2::new(0.9, 0.0),
        ]
    );
}

#[test]
fn sequence_region_attachment_uses_frame_atlas_trim_and_rotation() {
    let atlas_text = r#"
sheet.png
size: 100, 100
flame01
  bounds: 50, 0, 20, 40
  offsets: 2, 4, 24, 48
  rotate: 90
flame02
  bounds: 0, 50, 20, 40
  offsets: 2, 4, 24, 48
  rotate: 90
"#;
    let atlas = parse_spine_atlas(atlas_text).unwrap();
    let json = r#"{
      "skeleton": { "spine": "4.2.33" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "s", "bone": "root", "attachment": "flame" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "s": {
            "flame": {
              "type": "region",
              "path": "flame",
              "width": 24,
              "height": 48,
              "sequence": { "count": 2, "start": 1, "digits": 2 }
            }
          }
        }
      }]
    }"#;
    let data = parse_spine_json(json).unwrap();
    let f1 = AssetId::new();
    let f2 = AssetId::new();
    let empty = BTreeMap::new();
    let resolve = |name: &str| match name {
        "flame01" => Some(f1),
        "flame02" => Some(f2),
        _ => None,
    };
    let ctx = SpineConvertContext {
        skeleton_name: "torch".to_owned(),
        skeleton_id: AssetId::new(),
        scale: 1.0,
        skin_ids: &empty,
        clip_ids: &empty,
        resolve_sprite: &resolve,
    };

    let converted = convert_spine_data(&data, Some(&atlas), &ctx).unwrap();
    let Attachment2D::Mesh(mesh) = &converted.skeleton.default_skin.entries[0].attachment else {
        panic!(
            "rotated/trimmed sequence region must emit a 4-corner MeshAttachment2D from frame region, got {:?}",
            converted.skeleton.default_skin.entries[0].attachment
        );
    };
    assert_eq!(mesh.sequence_frames, vec![f1, f2]);
    let VertexVertices2D::Local(corners) = &mesh.vertices else {
        panic!("expected unweighted local quad corners");
    };
    assert_eq!(
        corners.as_slice(),
        &[
            Vec2::new(-10.0, -20.0),
            Vec2::new(10.0, -20.0),
            Vec2::new(10.0, 20.0),
            Vec2::new(-10.0, 20.0),
        ]
        .to_script()
    );

    let mut mismatched = atlas;
    mismatched.regions[1].degrees = 0;
    assert!(matches!(
        convert_spine_data(&data, Some(&mismatched), &ctx),
        Err(SpineConvertError::InconsistentSequenceRegions { .. })
    ));
}

#[test]
fn clamps_small_negative_weight_rounding_overshoot_while_rejecting_large_negatives() {
    let make_json = |w0: f32, w1: f32| {
        format!(
            r#"{{
              "skeleton": {{ "spine": "4.2.22" }},
              "bones": [{{ "name": "root" }}, {{ "name": "head", "parent": "root" }}],
              "slots": [{{ "name": "s", "bone": "root", "attachment": "m" }}],
              "skins": [{{
                "name": "default",
                "attachments": {{
                  "s": {{
                    "m": {{
                      "type": "mesh",
                      "uvs": [0, 0, 1, 0, 0, 1],
                      "vertices": [
                        2, 0, 1.0, 2.0, {w0}, 1, 3.0, 4.0, {w1},
                        1, 0, 10.0, 0.0, 1.0,
                        1, 0, 0.0, 10.0, 1.0
                      ],
                      "triangles": [0, 1, 2],
                      "hull": 3
                    }}
                  }}
                }}
              }}],
              "animations": {{
                "flex": {{
                  "attachments": {{
                    "default": {{
                      "s": {{
                        "m": {{
                          "deform": [{{ "time": 0.0, "offset": 2, "vertices": [0.5, -0.5] }}]
                        }}
                      }}
                    }}
                  }}
                }}
              }}
            }}"#
        )
    };

    let sprite = AssetId::new();
    let clip_ids = BTreeMap::from([("flex".to_owned(), AssetId::new())]);
    let empty_skins = BTreeMap::new();
    let resolve = |_: &str| Some(sprite);
    let ctx = SpineConvertContext {
        skeleton_name: "head".to_owned(),
        skeleton_id: AssetId::new(),
        scale: 1.0,
        skin_ids: &empty_skins,
        clip_ids: &clip_ids,
        resolve_sprite: &resolve,
    };

    let small_rounding = parse_spine_json(&make_json(1.00135, -0.00135)).unwrap();
    let converted = convert_spine_data(&small_rounding, None, &ctx).expect("tiny negative rounding overshoot converts");
    let Attachment2D::Mesh(mesh) = &converted.skeleton.default_skin.entries[0].attachment else {
        panic!("expected Mesh attachment");
    };
    assert_eq!(mesh.vertices.bind_entry_count(), 4);

    let large_negative = parse_spine_json(&make_json(1.25, -0.25)).unwrap();
    assert!(matches!(
        convert_spine_data(&large_negative, None, &ctx),
        Err(SpineConvertError::SkinInfluence { .. })
    ));

    // Open Spine 4.2 path attachments export `knot_count` (`vertexCount / 3`) lengths
    // including the reserved closing-segment slot; conversion trims open paths to `knot_count - 1`.
    let open_path_json = r#"{
      "skeleton": { "spine": "4.2.22" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "p", "bone": "root", "attachment": "chain" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "p": {
            "chain": {
              "type": "path", "closed": false, "constantSpeed": true,
              "vertexCount": 9,
              "vertices": [-5, 0, 0, 0, 5, 0, 15, 0, 20, 0, 25, 0, 35, 0, 40, 0, 45, 0],
              "lengths": [20.0, 40.0, 80.0]
            }
          }
        }
      }]
    }"#;
    let open_path_data = parse_spine_json(open_path_json).unwrap();
    let converted_path = convert_spine_data(&open_path_data, None, &ctx).expect("open Spine 4.2 path converts");
    let Attachment2D::Path(path_att) = &converted_path.skeleton.default_skin.entries[0].attachment else {
        panic!("expected Path attachment");
    };
    assert_eq!(path_att.lengths, vec![20.0, 40.0]);
}
