use acacia_animation2d::skeleton::{BoneInheritMode, PathPositionMode, PathRotateMode, PathSpacingMode, SlotBlendMode};
use acacia_animation2d::tracks::{PhysicsChannel2D, SequenceMode2D};

use crate::model::{SpineAttachment, SpineCurveSegment, SpineFormatError, SpineTimeline, SpineVertices};

use super::*;

#[test]
fn parses_full_spine42_json_rig_and_all_timeline_kinds() {
    let json = r#"{
      "skeleton": {
        "hash": "abc", "spine": "4.2.33", "x": -10, "y": 0,
        "width": 100, "height": 200, "referenceScale": 100, "fps": 60
      },
      "bones": [
        { "name": "root" },
        {
          "name": "arm", "parent": "root", "length": 50, "x": 10, "y": 20,
          "rotation": 45, "scaleX": 1.2, "scaleY": 0.9, "shearX": 5, "shearY": -5,
          "inherit": "noScale", "skin": true
        },
        { "name": "hand", "parent": "arm", "length": 30 },
        { "name": "target", "parent": "root", "x": 80, "y": 40 }
      ],
      "slots": [
        {
          "name": "body", "bone": "root", "color": "ff8040ff", "dark": "102030",
          "attachment": "torso", "blend": "additive"
        },
        { "name": "trail", "bone": "root", "attachment": "ribbon" },
        { "name": "fx", "bone": "hand", "attachment": "muzzle" }
      ],
      "ik": [{
        "name": "arm_ik", "order": 0, "bones": ["arm", "hand"], "target": "target",
        "mix": 0.75, "softness": 4.0, "bendPositive": false,
        "compress": true, "stretch": true, "uniform": true
      }],
      "transform": [{
        "name": "hand_tf", "order": 1, "bones": ["hand"], "target": "target",
        "rotation": 15, "x": 5, "y": -5, "mixRotate": 0.5, "mixX": 0.8,
        "local": true, "relative": true
      }],
      "path": [{
        "name": "arm_path", "order": 2, "bones": ["arm", "hand"], "target": "trail",
        "positionMode": "fixed", "spacingMode": "percent", "rotateMode": "chainScale",
        "rotation": 10, "position": 5, "spacing": 0.25
      }],
      "physics": [{
        "name": "hand_phys", "order": 3, "bone": "hand", "x": 1.0, "y": 0.5,
        "rotate": 1.0, "limit": 200, "fps": 60, "inertia": 0.7, "strength": 120,
        "damping": 0.85, "mass": 2.0, "wind": 0.5, "gravity": -9.8,
        "mix": 0.9, "windGlobal": true
      }],
      "skins": [
        {
          "name": "default",
          "attachments": {
            "body": {
              "torso": {
                "type": "region", "path": "hero_torso", "x": 1, "y": 2,
                "rotation": 30, "width": 64, "height": 64,
                "sequence": { "count": 2, "start": 1, "digits": 2 }
              },
              "mesh_body": {
                "type": "mesh",
                "uvs": [0, 0, 1, 0, 0.5, 1],
                "vertices": [1, 0, 0, 0, 1.0, 2, 0, 10, 0, 0.4, 1, 5, 2, 0.6, 1, 1, 5, 10, 1.0],
                "triangles": [0, 1, 2],
                "hull": 3
              },
              "hit": { "type": "boundingbox", "vertexCount": 3, "vertices": [0, 0, 10, 0, 5, 10] },
              "clip": { "type": "clipping", "end": "fx", "vertexCount": 3, "vertices": [0, 0, 10, 0, 5, 10] }
            },
            "trail": {
              "ribbon": {
                "type": "path", "vertexCount": 6,
                "vertices": [-5, 0, 0, 0, 5, 0, 15, 0, 20, 0, 25, 0],
                "lengths": [20.0], "closed": false, "constantSpeed": true
              }
            },
            "fx": {
              "muzzle": { "type": "point", "x": 12, "y": -3, "rotation": 90 }
            }
          }
        },
        {
          "name": "armor",
          "bones": ["arm"],
          "ik": ["arm_ik"],
          "attachments": {
            "body": {
              "mesh_body": {
                "type": "linkedmesh", "skin": "default", "parent": "mesh_body",
                "path": "armor_torso", "timelines": true
              }
            }
          }
        }
      ],
      "events": {
        "step": {
          "int": 1, "float": 0.5, "string": "grass",
          "audio": "step.ogg", "volume": 0.8, "balance": -0.2
        }
      },
      "animations": {
        "walk": {
          "bones": {
            "arm": {
              "rotate": [{ "time": 0, "value": 0, "curve": [0.1, 10, 0.4, 80] }, { "time": 0.5, "value": 90 }],
              "translate": [{ "time": 0, "x": 0, "y": 0, "curve": "stepped" }, { "time": 0.5, "x": 10, "y": 20 }],
              "scale": [{ "time": 0, "x": 1, "y": 1 }],
              "shear": [{ "time": 0, "x": 0, "y": 5 }],
              "inherit": [{ "time": 0, "inherit": "onlyTranslation" }]
            }
          },
          "slots": {
            "body": {
              "attachment": [{ "time": 0, "name": "torso" }, { "time": 0.25 }],
              "rgba": [{ "time": 0, "color": "ffffffff" }, { "time": 0.5, "color": "80808080" }],
              "rgba2": [{ "time": 0, "light": "ffffffff", "dark": "000000" }]
            }
          },
          "ik": { "arm_ik": [{ "time": 0, "mix": 0.5, "softness": 2.0, "bendPositive": false }] },
          "transform": { "hand_tf": [{ "time": 0, "mixRotate": 0.25, "mixX": 0.5 }] },
          "path": {
            "arm_path": {
              "position": [{ "time": 0, "value": 10.0 }],
              "mix": [{ "time": 0, "mixRotate": 0.5, "mixX": 1.0 }]
            }
          },
          "physics": {
            "": { "reset": [{ "time": 0.25 }] },
            "hand_phys": { "wind": [{ "time": 0, "value": 2.5 }] }
          },
          "attachments": {
            "default": {
              "body": {
                "mesh_body": { "deform": [{ "time": 0, "offset": 2, "vertices": [1.0, -1.0] }] },
                "torso": { "sequence": [{ "time": 0, "mode": "loop", "index": 0, "delay": 0.1 }] }
              }
            }
          },
          "drawOrder": [{ "time": 0.2, "offsets": [{ "slot": "body", "offset": 1 }] }],
          "events": [{ "time": 0.3, "name": "step", "int": 2 }]
        }
      }
    }"#;

    let data = parse_spine_json(json).expect("valid Spine 4.2 JSON");
    assert_eq!(data.bones.len(), 4);
    assert_eq!(data.bones[1].inherit, BoneInheritMode::NoScale);
    assert_eq!(data.slots[0].blend_mode, SlotBlendMode::Additive);
    assert!(data.slots[0].dark_color.is_some());
    assert_eq!(data.ik_constraints[0].bend_direction, -1);
    assert_eq!(data.path_constraints[0].position_mode, PathPositionMode::Fixed);
    assert_eq!(data.path_constraints[0].spacing_mode, PathSpacingMode::Percent);
    assert_eq!(data.path_constraints[0].rotate_mode, PathRotateMode::ChainScale);
    assert!((data.physics_constraints[0].mass_inverse - 0.5).abs() < 1e-6);
    assert_eq!(data.skins.len(), 2);

    let default_skin = &data.skins[0];
    let mesh_hull = default_skin
        .attachments
        .iter()
        .find_map(|a| match &a.attachment {
            SpineAttachment::Mesh {
                vertices: SpineVertices::Weighted(_),
                hull_length,
                ..
            } => Some(*hull_length),
            _ => None,
        })
        .expect("weighted mesh attachment");
    assert_eq!(mesh_hull, 3);
    assert!(data.skins[1].attachments.iter().any(|a| matches!(
        &a.attachment,
        SpineAttachment::LinkedMesh { parent, .. } if parent == "mesh_body"
    )));

    let walk = &data.animations[0];
    assert_eq!(walk.name, "walk");
    assert_eq!(walk.events.len(), 1);
    assert_eq!(walk.events[0].int_value, 2);
    assert!(walk.timelines.iter().any(|tl| matches!(
        tl,
        SpineTimeline::BoneRotate { keys, .. } if matches!(keys[0].curve, SpineCurveSegment::Bezier(_))
    )));
    assert!(walk.timelines.iter().any(|tl| matches!(
        tl,
        SpineTimeline::Physics {
            constraint: Some(0),
            channel: PhysicsChannel2D::Wind,
            ..
        }
    )));
    assert!(walk.timelines.iter().any(|tl| matches!(
        tl,
        SpineTimeline::Sequence { keys, .. } if keys[0].mode == SequenceMode2D::Loop
    )));
}

#[test]
fn rejects_unsupported_version_and_malformed_references() {
    let old_ver = r#"{ "skeleton": { "spine": "3.8.99" }, "bones": [{ "name": "root" }] }"#;
    assert!(matches!(
        parse_spine_json(old_ver),
        Err(SpineFormatError::UnsupportedVersion { .. })
    ));

    let bad_bone = r#"{
        "skeleton": { "spine": "4.2.0" },
        "bones": [{ "name": "root" }],
        "slots": [{ "name": "s", "bone": "missing" }]
    }"#;
    assert!(matches!(
        parse_spine_json(bad_bone),
        Err(SpineFormatError::UnknownReference { kind: "bone", .. })
    ));

    let bad_color = r#"{
        "skeleton": { "spine": "4.2.0" },
        "bones": [{ "name": "root" }],
        "slots": [{ "name": "s", "bone": "root", "color": "zzzz" }]
    }"#;
    assert!(matches!(
        parse_spine_json(bad_color),
        Err(SpineFormatError::InvalidHexColor { .. })
    ));
}

#[test]
fn rejects_unknown_timeline_kinds_and_excess_mesh_hull() {
    let cases = [
        (
            "twist",
            r#"{
              "skeleton": { "spine": "4.2.0" },
              "bones": [{ "name": "root" }],
              "animations": { "a": { "bones": { "root": { "twist": [{ "time": 0, "value": 1 }] } } } }
            }"#,
        ),
        (
            "color",
            r#"{
              "skeleton": { "spine": "4.2.0" },
              "bones": [{ "name": "root" }],
              "slots": [{ "name": "s", "bone": "root" }],
              "animations": { "a": { "slots": { "s": { "color": [{ "time": 0, "color": "ffffffff" }] } } } }
            }"#,
        ),
        (
            "tension",
            r#"{
              "skeleton": { "spine": "4.2.0" },
              "bones": [{ "name": "root" }],
              "slots": [{ "name": "p", "bone": "root" }],
              "path": [{ "name": "pc", "bones": ["root"], "target": "p" }],
              "animations": { "a": { "path": { "pc": { "tension": [{ "time": 0, "value": 1 }] } } } }
            }"#,
        ),
        (
            "torque",
            r#"{
              "skeleton": { "spine": "4.2.0" },
              "bones": [{ "name": "root" }],
              "physics": [{ "name": "ph", "bone": "root" }],
              "animations": { "a": { "physics": { "ph": { "torque": [{ "time": 0, "value": 1 }] } } } }
            }"#,
        ),
        (
            "tint",
            r#"{
              "skeleton": { "spine": "4.2.0" },
              "bones": [{ "name": "root" }],
              "slots": [{ "name": "s", "bone": "root" }],
              "animations": { "a": { "attachments": { "default": { "s": { "att": { "tint": [{}] } } } } } }
            }"#,
        ),
        (
            "ffd",
            r#"{
              "skeleton": { "spine": "4.2.0" },
              "bones": [{ "name": "root" }],
              "animations": { "a": { "ffd": {} } }
            }"#,
        ),
    ];

    for (expected_kind, json) in cases {
        let err = parse_spine_json(json)
            .expect_err("unknown timeline kind must not be dropped silently")
            .to_string();
        assert!(
            err.contains(expected_kind),
            "expected error naming '{expected_kind}', got: {err}"
        );
    }

    let excess_hull = r#"{
      "skeleton": { "spine": "4.2.0" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "s", "bone": "root" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "s": {
            "m": {
              "type": "mesh",
              "uvs": [0, 0, 1, 0, 0.5, 1],
              "vertices": [0, 0, 10, 0, 5, 10],
              "triangles": [0, 1, 2],
              "hull": 4
            }
          }
        }
      }]
    }"#;
    assert!(matches!(
        parse_spine_json(excess_hull),
        Err(SpineFormatError::InvalidGeometry { .. })
    ));
}

#[test]
fn rejects_oversized_sequence_count_and_digits() {
    let huge_count = r#"{
      "skeleton": { "spine": "4.2.0" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "s", "bone": "root" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "s": {
            "fx": {
              "type": "region",
              "width": 8,
              "height": 8,
              "sequence": { "count": 4097, "start": 1, "digits": 2 }
            }
          }
        }
      }]
    }"#;
    let res_count = parse_spine_json(huge_count);
    assert!(
        matches!(
            res_count,
            Err(SpineFormatError::CountLimitExceeded {
                kind: "sequence.count",
                ..
            })
        ),
        "expected CountLimitExceeded for sequence.count, got {res_count:?}"
    );

    let huge_digits = r#"{
      "skeleton": { "spine": "4.2.0" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "s", "bone": "root" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "s": {
            "fx": {
              "type": "region",
              "width": 8,
              "height": 8,
              "sequence": { "count": 2, "start": 1, "digits": 17 }
            }
          }
        }
      }]
    }"#;
    let res_digits = parse_spine_json(huge_digits);
    assert!(
        matches!(
            res_digits,
            Err(SpineFormatError::CountLimitExceeded {
                kind: "sequence.digits",
                ..
            })
        ),
        "expected CountLimitExceeded for sequence.digits, got {res_digits:?}"
    );
}

#[test]
fn parses_physics_mass_timeline_and_inherits_sequence_delay_across_frames() {
    let json = r#"{
      "skeleton": { "spine": "4.2.22" },
      "bones": [{ "name": "root" }],
      "slots": [{ "name": "wing", "bone": "root", "attachment": "wing" }],
      "physics": [{ "name": "belly", "bone": "root" }],
      "skins": [{
        "name": "default",
        "attachments": {
          "wing": {
            "wing": {
              "type": "region", "width": 32, "height": 32,
              "sequence": { "count": 4, "start": 1, "digits": 2 }
            }
          }
        }
      }],
      "animations": {
        "fly": {
          "physics": {
            "belly": {
              "mass": [{ "time": 0.0, "value": 0.23 }, { "time": 0.5, "value": 0.39 }]
            }
          },
          "attachments": {
            "default": {
              "wing": {
                "wing": {
                  "sequence": [
                    { "mode": "loop", "delay": 0.0667 },
                    { "time": 0.6 },
                    { "time": 0.7333, "mode": "loop", "index": 1 },
                    { "time": 0.8, "mode": "loop", "index": 2, "delay": 0.0333 },
                    { "time": 0.9667, "index": 3 }
                  ]
                }
              }
            }
          }
        }
      }
    }"#;

    let data = parse_spine_json(json).expect("physics mass and sequence frames must parse");
    let anim = &data.animations[0];
    assert!(anim.timelines.iter().any(|tl| matches!(
        tl,
        SpineTimeline::Physics {
            constraint: Some(0),
            channel: PhysicsChannel2D::Mass,
            keys,
        } if (keys[0].values[0] - 0.23).abs() < 1e-6 && (keys[1].values[0] - 0.39).abs() < 1e-6
    )));
    let seq_keys = anim
        .timelines
        .iter()
        .find_map(|tl| match tl {
            SpineTimeline::Sequence { keys, .. } => Some(keys),
            _ => None,
        })
        .expect("sequence timeline");
    assert_eq!(seq_keys.len(), 5);
    assert!((seq_keys[0].delay - 0.0667).abs() < 1e-6);
    assert!((seq_keys[1].delay - 0.0667).abs() < 1e-6);
    assert!((seq_keys[2].delay - 0.0667).abs() < 1e-6);
    assert!((seq_keys[3].delay - 0.0333).abs() < 1e-6);
    assert!((seq_keys[4].delay - 0.0333).abs() < 1e-6);
}
