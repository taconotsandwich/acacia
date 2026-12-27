use crate::json::parse_spine_json;
use crate::model::SpineFormatError;
use crate::skel::parse_spine_skel;

use super::{SkelWriter, write_minimal_header};

#[test]
fn binary_skel_verifies_path_physics_forward_linkedmesh_region_sequence_and_timelines() {
    let mut w = SkelWriter::new();
    write_minimal_header(&mut w);

    // String table: 1="guide", 2="wing", 3="armor_mesh", 4="base_mesh"
    w.varint(4, true);
    w.string(Some("guide"));
    w.string(Some("wing"));
    w.string(Some("armor_mesh"));
    w.string(Some("base_mesh"));

    // Bones: 0="root", 1="rider"
    w.varint(2, true);
    for (i, (name, len)) in [("root", 0.0_f32), ("rider", 12.0_f32)].into_iter().enumerate() {
        w.string(Some(name));
        if i > 0 {
            w.varint(0, true);
        }
        for v in [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, len] {
            w.f32_be(v);
        }
        w.u8(0);
        w.bool(false);
    }

    // Slots: 0="rail" (guide), 1="fx" (wing, dark=#000000), 2="body" (None)
    w.varint(3, true);
    for (name, bone, dark, att_ref) in [
        ("rail", 0, -1_i32, 1),
        ("fx", 1, 0x000000_i32, 2),
        ("body", 1, -1_i32, 0),
    ] {
        w.string(Some(name));
        w.varint(bone, true);
        w.rgba(255, 255, 255, 255);
        w.i32_be(dark);
        w.varint(att_ref, true);
        w.varint(0, true);
    }

    // 0 IK, 0 transform
    w.varint(0, true);
    w.varint(0, true);

    // 1 path constraint ("ride_path": order=0, skin=false, bones=[1], target_slot=0,
    // flags: percent(1) | proportional(3<<1=6) | chainScale(2<<3=16) | offset_rot(128) = 0x97)
    w.varint(1, true);
    w.string(Some("ride_path"));
    w.varint(0, true);
    w.bool(false);
    w.varint(1, true);
    w.varint(1, true);
    w.varint(0, true);
    w.u8(0x97);
    w.f32_be(15.0);
    w.f32_be(0.25);
    w.f32_be(0.5);
    w.f32_be(1.0);
    w.f32_be(1.0);
    w.f32_be(1.0);

    // 1 physics constraint ("sway": order=1, bone=1, f1=2|8|64|128=0xCA,
    // fps=60, inertia=0.8, strength=90, damping=0.9, mass_inv=4.0, wind=1.5, gravity=-5.0, f2=0x10)
    w.varint(1, true);
    w.string(Some("sway"));
    w.varint(1, true);
    w.varint(1, true);
    w.u8(0xCA);
    w.f32_be(1.0);
    w.f32_be(0.5);
    w.f32_be(1200.0);
    w.u8(60);
    w.f32_be(0.8);
    w.f32_be(90.0);
    w.f32_be(0.9);
    w.f32_be(4.0);
    w.f32_be(1.5);
    w.f32_be(-5.0);
    w.u8(0x10);

    // Default skin (index 0): slot 0 Path "guide", slot 1 Region+Sequence "wing"
    w.varint(2, true);
    w.varint(0, true);
    w.varint(1, true);
    w.varint(1, true);
    w.u8(0x34);
    w.varint(6, true);
    for (vx, vy) in [
        (-5.0, 0.0),
        (0.0, 0.0),
        (5.0, 0.0),
        (15.0, 0.0),
        (20.0, 0.0),
        (25.0, 0.0),
    ] {
        w.f32_be(vx);
        w.f32_be(vy);
    }
    w.f32_be(20.0);
    w.f32_be(40.0);

    w.varint(1, true);
    w.varint(1, true);
    w.varint(2, true);
    w.u8(0x40);
    w.varint(3, true);
    w.varint(1, true);
    w.varint(2, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.f32_be(0.0);
    w.f32_be(1.0);
    w.f32_be(1.0);
    w.f32_be(16.0);
    w.f32_be(16.0);

    // 2 named skins: skin 1 ("knight_var") forward-references skin 2 ("knight_base")!
    w.varint(2, true);

    w.string(Some("knight_var"));
    for _ in 0..5 {
        w.varint(0, true);
    }
    w.varint(1, true);
    w.varint(2, true);
    w.varint(1, true);
    w.varint(4, true);
    w.u8(3 | 16 | 128);
    w.varint(3, true);
    w.varint(2, true);
    w.varint(4, true);

    w.string(Some("knight_base"));
    for _ in 0..5 {
        w.varint(0, true);
    }
    w.varint(1, true);
    w.varint(2, true);
    w.varint(1, true);
    w.varint(4, true);
    w.u8(2);
    w.varint(3, true);
    w.varint(3, true);
    for (vx, vy) in [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)] {
        w.f32_be(vx);
        w.f32_be(vy);
    }
    for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
        w.f32_be(u);
        w.f32_be(v);
    }
    for tri in [0, 1, 2] {
        w.varint(tri, true);
    }

    // 0 events, 1 animation ("act")
    w.varint(0, true);
    w.varint(1, true);
    w.string(Some("act"));
    w.varint(10, true);

    // Slot 1 Rgba2 (kind 3)
    w.varint(1, true);
    w.varint(1, true);
    w.varint(1, true);
    w.u8(3);
    w.varint(1, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.rgba(255, 255, 255, 255);
    w.buf.extend_from_slice(&[0, 0, 0]);

    // Bone 1 TranslateX (2) & TranslateY (3)
    w.varint(1, true);
    w.varint(1, true);
    w.varint(2, true);
    for (kind, val) in [(2_u8, 4.0_f32), (3_u8, -2.0_f32)] {
        w.u8(kind);
        w.varint(1, true);
        w.varint(0, true);
        w.f32_be(0.0);
        w.f32_be(val);
    }

    // 0 IK, 0 transform
    w.varint(0, true);
    w.varint(0, true);

    // Path constraint 0 PathPosition (kind 0)
    w.varint(1, true);
    w.varint(0, true);
    w.varint(1, true);
    w.u8(0);
    w.varint(1, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.f32_be(0.75);

    // Physics timelines: global (0) Wind(5), plus constraint 0 (1) Damping/Inertia/Mass/Reset/Strength
    w.varint(2, true);
    w.varint(0, true);
    w.varint(1, true);
    w.u8(5);
    w.varint(1, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.f32_be(-2.5);
    w.varint(1, true);
    w.varint(5, true);
    for (kind, val) in [(2_u8, 0.75_f32), (0_u8, 0.5), (4_u8, 0.25)] {
        w.u8(kind);
        w.varint(1, true);
        w.varint(0, true);
        w.f32_be(0.0);
        w.f32_be(val);
    }
    w.u8(8);
    w.varint(2, true);
    w.f32_be(0.25);
    w.f32_be(0.5);
    w.u8(1);
    w.varint(1, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.f32_be(80.0);

    // Attachment sequence timeline: skin 0 ("default"), slot 1, "wing", kind=1 (Sequence)
    w.varint(1, true);
    w.varint(0, true);
    w.varint(1, true);
    w.varint(1, true);
    w.varint(1, true);
    w.varint(2, true);
    w.u8(1);
    w.varint(2, true);
    w.f32_be(0.0);
    w.i32_be(2);
    w.f32_be(0.1);
    w.f32_be(0.4);
    w.i32_be(2 << 4);
    w.f32_be(0.1);

    // 0 drawOrder, 0 events
    w.varint(0, true);
    w.varint(0, true);

    let from_skel = parse_spine_skel(&w.buf).expect("verified .skel features must parse");

    let json = r#"{
      "skeleton": {
        "hash": "5566778811223344", "spine": "4.2.22", "x": 0, "y": 0,
        "width": 100, "height": 100, "referenceScale": 100, "fps": 30
      },
      "bones": [
        { "name": "root" },
        { "name": "rider", "parent": "root", "length": 12 }
      ],
      "slots": [
        { "name": "rail", "bone": "root", "attachment": "guide" },
        { "name": "fx", "bone": "rider", "dark": "000000", "attachment": "wing" },
        { "name": "body", "bone": "rider" }
      ],
      "path": [{
        "name": "ride_path", "bones": ["rider"], "target": "rail",
        "positionMode": "percent", "spacingMode": "proportional", "rotateMode": "chainScale",
        "rotation": 15, "position": 0.25, "spacing": 0.5
      }],
      "physics": [{
        "name": "sway", "order": 1, "bone": "rider", "x": 1.0, "rotate": 0.5,
        "limit": 1200, "fps": 60, "inertia": 0.8, "strength": 90, "damping": 0.9,
        "mass": 0.25, "wind": 1.5, "gravity": -5.0, "windGlobal": true
      }],
      "skins": [
        {
          "name": "default",
          "attachments": {
            "rail": {
              "guide": {
                "type": "path", "closed": true, "constantSpeed": true,
                "vertexCount": 6, "vertices": [-5, 0, 0, 0, 5, 0, 15, 0, 20, 0, 25, 0],
                "lengths": [20, 40]
              }
            },
            "fx": {
              "wing": {
                "type": "region", "width": 16, "height": 16,
                "sequence": { "count": 3, "start": 1, "digits": 2, "setup": 0 }
              }
            }
          }
        },
        {
          "name": "knight_var",
          "attachments": {
            "body": {
              "base_mesh": {
                "type": "linkedmesh", "path": "armor_mesh", "skin": "knight_base",
                "parent": "base_mesh", "timelines": true
              }
            }
          }
        },
        {
          "name": "knight_base",
          "attachments": {
            "body": {
              "base_mesh": {
                "type": "mesh", "hull": 3,
                "uvs": [0, 0, 1, 0, 0, 1],
                "triangles": [0, 1, 2],
                "vertices": [0, 0, 10, 0, 0, 10]
              }
            }
          }
        }
      ],
      "animations": {
        "act": {
          "slots": {
            "fx": { "rgba2": [{ "time": 0.0, "light": "ffffffff", "dark": "000000" }] }
          },
          "bones": {
            "rider": {
              "translatex": [{ "time": 0.0, "value": 4.0 }],
              "translatey": [{ "time": 0.0, "value": -2.0 }]
            }
          },
          "path": {
            "ride_path": { "position": [{ "time": 0.0, "value": 0.75 }] }
          },
          "physics": {
            "": { "wind": [{ "time": 0.0, "value": -2.5 }] },
            "sway": {
              "inertia": [{ "time": 0.0, "value": 0.5 }],
              "strength": [{ "time": 0.0, "value": 80.0 }],
              "damping": [{ "time": 0.0, "value": 0.75 }],
              "mass": [{ "time": 0.0, "value": 0.25 }],
              "reset": [{ "time": 0.25 }, { "time": 0.5 }]
            }
          },
          "attachments": {
            "default": {
              "fx": {
                "wing": {
                  "sequence": [
                    { "time": 0.0, "mode": "loop", "index": 0, "delay": 0.1 },
                    { "time": 0.4, "index": 2 }
                  ]
                }
              }
            }
          }
        }
      }
    }"#;

    let mut from_json = parse_spine_json(json).expect("equivalent JSON must parse");
    for skin in &mut from_json.skins {
        skin.attachments
            .sort_by(|a, b| (a.slot, &a.name).cmp(&(b.slot, &b.name)));
    }
    assert_eq!(from_skel, from_json);
}

#[test]
fn rejects_unverified_binary_sections_with_explicit_error() {
    let build_with = |patch: &dyn Fn(&mut SkelWriter)| -> SpineFormatError {
        let mut w = SkelWriter::new();
        write_minimal_header(&mut w);
        w.varint(1, true);
        w.string(Some("att"));
        w.varint(1, true);
        w.string(Some("root"));
        for v in [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0] {
            w.f32_be(v);
        }
        w.u8(0);
        w.bool(false);
        w.varint(1, true);
        w.string(Some("s0"));
        w.varint(0, true);
        w.rgba(255, 255, 255, 255);
        w.i32_be(-1);
        w.varint(0, true);
        w.varint(0, true);
        patch(&mut w);
        parse_spine_skel(&w.buf).expect_err("unverified section must fail")
    };

    assert_eq!(
        build_with(&|w| {
            for _ in 0..4 {
                w.varint(0, true);
            }
            w.varint(1, true);
            w.varint(0, true);
            w.varint(1, true);
            w.varint(1, true);
            w.u8(5);
        }),
        SpineFormatError::UnverifiedBinaryFeature {
            feature: "point attachments"
        }
    );

    for (flags, expected) in [(2 | 64, "mesh attachment sequences"), (3 | 64, "linked mesh sequences")] {
        assert_eq!(
            build_with(&|w| {
                for _ in 0..4 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.varint(0, true);
                w.varint(1, true);
                w.varint(1, true);
                w.u8(flags);
            }),
            SpineFormatError::UnverifiedBinaryFeature { feature: expected }
        );
    }

    for (kind, expected) in [
        (2_u8, "slot rgb timelines"),
        (4_u8, "slot rgb2 timelines"),
        (5_u8, "slot alpha timelines"),
    ] {
        assert_eq!(
            build_with(&|w| {
                for _ in 0..7 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.string(Some("a"));
                w.varint(1, true);
                w.varint(1, true);
                w.varint(0, true);
                w.varint(1, true);
                w.u8(kind);
                w.varint(1, true);
            }),
            SpineFormatError::UnverifiedBinaryFeature { feature: expected }
        );
    }

    for (kind, expected) in [
        (5_u8, "bone scalex timelines"),
        (6_u8, "bone scaley timelines"),
        (8_u8, "bone shearx timelines"),
        (9_u8, "bone sheary timelines"),
        (10_u8, "bone inherit timelines"),
    ] {
        assert_eq!(
            build_with(&|w| {
                for _ in 0..7 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.string(Some("a"));
                w.varint(1, true);
                w.varint(0, true);
                w.varint(1, true);
                w.varint(0, true);
                w.varint(1, true);
                w.u8(kind);
                w.varint(1, true);
            }),
            SpineFormatError::UnverifiedBinaryFeature { feature: expected }
        );
    }

    for (kind, expected) in [(1_u8, "path spacing timelines"), (2_u8, "path mix timelines")] {
        assert_eq!(
            build_with(&|w| {
                w.varint(0, true);
                w.varint(0, true);
                w.varint(1, true);
                w.string(Some("pc"));
                w.varint(0, true);
                w.bool(false);
                w.varint(1, true);
                w.varint(0, true);
                w.varint(0, true);
                w.u8(0);
                for _ in 0..5 {
                    w.f32_be(0.0);
                }
                for _ in 0..4 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.string(Some("a"));
                w.varint(1, true);
                for _ in 0..4 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.varint(0, true);
                w.varint(1, true);
                w.u8(kind);
                w.varint(1, true);
            }),
            SpineFormatError::UnverifiedBinaryFeature { feature: expected }
        );
    }

    for (kind, expected) in [
        (3_u8, "physics timeline kind 3"),
        (6_u8, "physics gravity timelines"),
        (7_u8, "physics mix timelines"),
    ] {
        assert_eq!(
            build_with(&|w| {
                for _ in 0..7 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.string(Some("a"));
                w.varint(1, true);
                for _ in 0..5 {
                    w.varint(0, true);
                }
                w.varint(1, true);
                w.varint(0, true);
                w.varint(1, true);
                w.u8(kind);
                w.varint(1, true);
            }),
            SpineFormatError::UnverifiedBinaryFeature { feature: expected }
        );
    }
}
