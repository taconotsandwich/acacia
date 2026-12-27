mod verified_and_unverified;

use crate::json::parse_spine_json;
use crate::model::SpineFormatError;

use super::*;

pub(super) struct SkelWriter {
    pub(super) buf: Vec<u8>,
}

impl SkelWriter {
    pub(super) fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub(super) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub(super) fn bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    pub(super) fn i32_be(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub(super) fn f32_be(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub(super) fn varint(&mut self, value: i32, optimize_positive: bool) {
        let mut v = if optimize_positive {
            value as u32
        } else {
            ((value << 1) ^ (value >> 31)) as u32
        };
        loop {
            let mut byte = (v & 0x7F) as u8;
            v >>= 7;
            if v != 0 {
                byte |= 0x80;
            }
            self.buf.push(byte);
            if v == 0 {
                break;
            }
        }
    }

    pub(super) fn string(&mut self, s: Option<&str>) {
        match s {
            None => self.varint(0, true),
            Some("") => self.varint(1, true),
            Some(text) => {
                self.varint((text.len() + 1) as i32, true);
                self.buf.extend_from_slice(text.as_bytes());
            }
        }
    }

    pub(super) fn rgba(&mut self, r: u8, g: u8, b: u8, a: u8) {
        self.buf.extend_from_slice(&[r, g, b, a]);
    }
}

pub(super) fn write_minimal_header(w: &mut SkelWriter) {
    w.i32_be(0x11223344);
    w.i32_be(0x55667788);
    w.string(Some("4.2.22"));
    w.f32_be(0.0);
    w.f32_be(0.0);
    w.f32_be(100.0);
    w.f32_be(100.0);
    w.f32_be(100.0);
    w.bool(false);
}

fn build_sample_skel() -> Vec<u8> {
    let mut w = SkelWriter::new();
    write_minimal_header(&mut w);

    // Shared string table: 1="torso", 2="hero_torso", 3="cape", 4="clip_mask"
    w.varint(4, true);
    w.string(Some("torso"));
    w.string(Some("hero_torso"));
    w.string(Some("cape"));
    w.string(Some("clip_mask"));

    // Bones: root (0), arm (1), target (2)
    w.varint(3, true);
    for (i, (name, rot, x, y, len, inh)) in [
        ("root", 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0_u8),
        ("arm", 30.0, 10.0, 20.0, 40.0, 3),
        ("target", 0.0, 25.0, 15.0, 0.0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        w.string(Some(name));
        if i > 0 {
            w.varint(0, true);
        }
        w.f32_be(rot);
        w.f32_be(x);
        w.f32_be(y);
        w.f32_be(1.0);
        w.f32_be(1.0);
        w.f32_be(0.0);
        w.f32_be(0.0);
        w.f32_be(len);
        w.u8(inh);
        w.bool(false);
    }

    // Slots: 0="clip" (clip_mask), 1="body" (torso), 2="cape_slot" (cape)
    w.varint(3, true);
    for (name, bone, att_ref) in [("clip", 0, 4), ("body", 1, 1), ("cape_slot", 1, 3)] {
        w.string(Some(name));
        w.varint(bone, true);
        w.rgba(255, 255, 255, 255);
        w.i32_be(-1);
        w.varint(att_ref, true);
        w.varint(0, true);
    }

    // 1 IK constraint ("arm_ik": 1-bone arm -> target, mix=0 -> flags=0x40)
    w.varint(1, true);
    w.string(Some("arm_ik"));
    w.varint(0, true);
    w.varint(1, true);
    w.varint(1, true);
    w.varint(2, true);
    w.u8(0x40);

    // 0 transform, 0 path, 0 physics
    w.varint(0, true);
    w.varint(0, true);
    w.varint(0, true);

    // Default skin: 3 slots
    w.varint(3, true);

    // Slot 0: Clipping "clip_mask", 0-based end_slot = 2 ("cape_slot")
    w.varint(0, true);
    w.varint(1, true);
    w.varint(4, true);
    w.u8(6);
    w.varint(2, true);
    w.varint(3, true);
    for (vx, vy) in [(-10.0, -10.0), (50.0, -10.0), (20.0, 50.0)] {
        w.f32_be(vx);
        w.f32_be(vy);
    }

    // Slot 1: Region "torso" (path = "hero_torso")
    w.varint(1, true);
    w.varint(1, true);
    w.varint(1, true);
    w.u8(16);
    w.varint(2, true);
    w.f32_be(5.0);
    w.f32_be(6.0);
    w.f32_be(1.0);
    w.f32_be(1.0);
    w.f32_be(32.0);
    w.f32_be(32.0);

    // Slot 2: Mesh "cape" (hull=4, vcount=4)
    w.varint(2, true);
    w.varint(1, true);
    w.varint(3, true);
    w.u8(2);
    w.varint(4, true);
    w.varint(4, true);
    for (vx, vy) in [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)] {
        w.f32_be(vx);
        w.f32_be(vy);
    }
    for (u, v) in [(0.0, 1.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0)] {
        w.f32_be(u);
        w.f32_be(v);
    }
    for tri_idx in [0, 1, 2, 0, 2, 3] {
        w.varint(tri_idx, true);
    }

    // Named skins: 0
    w.varint(0, true);

    // Events: 1 ("hit")
    w.varint(1, true);
    w.string(Some("hit"));
    w.varint(7, false);
    w.f32_be(0.25);
    w.string(Some("impact"));
    w.string(None);

    // Animations: 1 ("idle")
    w.varint(1, true);
    w.string(Some("idle"));
    w.varint(4, true);

    // 0 slot timelines
    w.varint(0, true);

    // 1 bone timeline (bone 1 Rotate: 2 keys)
    w.varint(1, true);
    w.varint(1, true);
    w.varint(1, true);
    w.u8(0);
    w.varint(2, true);
    w.varint(1, true);
    w.f32_be(0.0);
    w.f32_be(0.0);
    w.f32_be(1.0);
    w.f32_be(90.0);
    w.u8(2);
    w.f32_be(0.2);
    w.f32_be(15.0);
    w.f32_be(0.8);
    w.f32_be(75.0);

    // 1 IK timeline
    w.varint(1, true);
    w.varint(0, true);
    w.varint(2, true);
    w.varint(2, true);
    w.u8(0x0a);
    w.f32_be(0.0);
    w.u8(0x89);
    w.f32_be(1.0);
    for h in [0.25, 0.0, 0.75, 1.0, 0.25, 0.0, 0.75, 0.0] {
        w.f32_be(h);
    }

    // 0 transform, 0 path, 0 physics
    w.varint(0, true);
    w.varint(0, true);
    w.varint(0, true);

    // 1 attachment deform timeline
    w.varint(1, true);
    w.varint(0, true);
    w.varint(1, true);
    w.varint(2, true);
    w.varint(1, true);
    w.varint(3, true);
    w.u8(0);
    w.varint(2, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.varint(0, true);
    w.f32_be(1.0);
    w.u8(1);
    w.varint(2, true);
    w.varint(2, true);
    w.f32_be(3.5);
    w.f32_be(-1.5);

    // 1 drawOrder key
    w.varint(1, true);
    w.f32_be(0.5);
    w.varint(1, true);
    w.varint(2, true);
    w.varint(-1, true);

    // 1 event key
    w.varint(1, true);
    w.f32_be(0.5);
    w.varint(0, true);
    w.varint(9, false);
    w.f32_be(0.75);
    w.string(Some("crit"));

    w.buf
}

#[test]
fn binary_skel_matches_equivalent_spine42_json() {
    let skel_bytes = build_sample_skel();
    let from_skel = parse_spine_skel(&skel_bytes).expect("valid .skel must parse");

    let json = r#"{
      "skeleton": {
        "hash": "5566778811223344", "spine": "4.2.22", "x": 0, "y": 0,
        "width": 100, "height": 100, "referenceScale": 100, "fps": 30
      },
      "bones": [
        { "name": "root" },
        { "name": "arm", "parent": "root", "rotation": 30, "x": 10, "y": 20, "length": 40, "inherit": "noScale" },
        { "name": "target", "parent": "root", "x": 25, "y": 15 }
      ],
      "slots": [
        { "name": "clip", "bone": "root", "attachment": "clip_mask" },
        { "name": "body", "bone": "arm", "attachment": "torso" },
        { "name": "cape_slot", "bone": "arm", "attachment": "cape" }
      ],
      "ik": [
        { "name": "arm_ik", "bones": ["arm"], "target": "target", "mix": 0 }
      ],
      "skins": [
        {
          "name": "default",
          "attachments": {
            "clip": {
              "clip_mask": {
                "type": "clipping", "end": "cape_slot",
                "vertexCount": 3, "vertices": [-10, -10, 50, -10, 20, 50]
              }
            },
            "body": {
              "torso": { "type": "region", "path": "hero_torso", "x": 5, "y": 6, "width": 32, "height": 32 }
            },
            "cape_slot": {
              "cape": {
                "type": "mesh", "hull": 4,
                "uvs": [0, 1, 1, 1, 1, 0, 0, 0],
                "triangles": [0, 1, 2, 0, 2, 3],
                "vertices": [0, 0, 16, 0, 16, 16, 0, 16]
              }
            }
          }
        }
      ],
      "events": {
        "hit": { "int": 7, "float": 0.25, "string": "impact" }
      },
      "animations": {
        "idle": {
          "bones": {
            "arm": {
              "rotate": [
                { "time": 0.0, "value": 0.0, "curve": [0.2, 15.0, 0.8, 75.0] },
                { "time": 1.0, "value": 90.0 }
              ]
            }
          },
          "ik": {
            "arm_ik": [
              { "time": 0.0, "mix": 0.0, "curve": [0.25, 0.0, 0.75, 1.0, 0.25, 0.0, 0.75, 0.0] },
              { "time": 1.0, "mix": 1.0 }
            ]
          },
          "attachments": {
            "default": {
              "cape_slot": {
                "cape": {
                  "deform": [
                    { "time": 0.0, "curve": "stepped" },
                    { "time": 1.0, "offset": 2, "vertices": [3.5, -1.5] }
                  ]
                }
              }
            }
          },
          "drawOrder": [
            { "time": 0.5, "offsets": [{ "slot": "cape_slot", "offset": -1 }] }
          ],
          "events": [
            { "time": 0.5, "name": "hit", "int": 9, "float": 0.75, "string": "crit" }
          ]
        }
      }
    }"#;

    let mut from_json = parse_spine_json(json).expect("valid .json must parse");
    for skin in &mut from_json.skins {
        skin.attachments
            .sort_by(|a, b| (a.slot, &a.name).cmp(&(b.slot, &b.name)));
    }
    assert_eq!(from_skel, from_json);
}

#[test]
fn empty_default_skin_does_not_shift_named_skin_indices() {
    let mut w = SkelWriter::new();
    write_minimal_header(&mut w);
    w.varint(1, true);
    w.string(Some("quad"));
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
    for _ in 0..4 {
        w.varint(0, true);
    }
    w.varint(0, true);
    w.varint(1, true);
    w.string(Some("hero"));
    for _ in 0..5 {
        w.varint(0, true);
    }
    w.varint(1, true);
    w.varint(0, true);
    w.varint(1, true);
    w.varint(1, true);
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
    w.varint(0, true);
    w.varint(1, true);
    w.string(Some("flex"));
    w.varint(1, true);
    for _ in 0..6 {
        w.varint(0, true);
    }
    w.varint(1, true);
    w.varint(0, true);
    w.varint(1, true);
    w.varint(0, true);
    w.varint(1, true);
    w.varint(1, true);
    w.u8(0);
    w.varint(1, true);
    w.varint(0, true);
    w.f32_be(0.0);
    w.varint(0, true);
    w.varint(0, true);
    w.varint(0, true);

    let data = parse_spine_skel(&w.buf).expect("empty default skin must parse");
    assert_eq!(data.skins.len(), 1);
    assert_eq!(data.skins[0].name, "hero");
    match &data.animations[0].timelines[0] {
        crate::model::SpineTimeline::Deform { skin, .. } => assert_eq!(skin, "hero"),
        other => panic!("expected Deform timeline on 'hero', got {other:?}"),
    }
}

#[test]
fn rejects_every_truncated_prefix_trailing_bytes_and_oversized_counts() {
    let valid = build_sample_skel();
    for len in 0..valid.len() {
        let err = parse_spine_skel(&valid[..len]).expect_err(&format!("truncated len {len} must fail"));
        assert!(
            matches!(err, SpineFormatError::UnexpectedEof { .. }),
            "len {len}: unexpected error {err}"
        );
    }

    let mut with_trailing = valid.clone();
    with_trailing.push(0);
    assert_eq!(
        parse_spine_skel(&with_trailing),
        Err(SpineFormatError::TrailingBytes { remaining: 1 })
    );

    let mut evil = SkelWriter::new();
    write_minimal_header(&mut evil);
    evil.varint(0, true);
    evil.varint(1_000_000, true);
    assert!(matches!(
        parse_spine_skel(&evil.buf),
        Err(SpineFormatError::CountLimitExceeded { kind: "bones", .. })
    ));

    let mut old = SkelWriter::new();
    old.i32_be(0);
    old.i32_be(0);
    old.string(Some("3.8.0"));
    assert!(matches!(
        parse_spine_skel(&old.buf),
        Err(SpineFormatError::UnsupportedVersion { .. })
    ));
}
