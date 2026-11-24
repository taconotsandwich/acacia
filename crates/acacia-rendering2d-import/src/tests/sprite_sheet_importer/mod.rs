use super::*;

#[test]
fn auto_detects_array_variant() {
    let json = r#"
{
  "frames": [
{
  "filename": "a.png",
  "frame": {"x": 0, "y": 0, "w": 16, "h": 16},
  "trimmed": false,
  "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16},
  "pivot": {"x": 0.5, "y": 0.5}
},
{
  "filename": "b.png",
  "frame": {"x": 16, "y": 0, "w": 16, "h": 16}
}
  ]
}
"#;
    let parsed = parse_metadata(json, SheetFormat::Auto).expect("parse");
    assert_eq!(parsed.frames.len(), 2);
    assert_eq!(parsed.frames[0].filename, "a.png");
    assert_eq!(parsed.frames[0].frame.w, 16);
    assert_eq!(parsed.frames[1].frame.x, 16);
}

#[test]
fn auto_detects_hash_variant() {
    let json = r#"
{
  "frames": {
"a.png": {"frame": {"x": 0, "y": 0, "w": 16, "h": 16}},
"b.png": {"frame": {"x": 16, "y": 0, "w": 16, "h": 16}}
  }
}
"#;
    let parsed = parse_metadata(json, SheetFormat::Auto).expect("parse");
    assert_eq!(parsed.frames.len(), 2);
    // BTreeMap orders alphabetically, so a.png comes first.
    assert_eq!(parsed.frames[0].filename, "a.png");
    assert_eq!(parsed.frames[1].filename, "b.png");
}

#[test]
fn sanitize_basis_strips_extension_and_paths() {
    assert_eq!(sanitize_basis("char/idle_0.png"), "char_idle_0");
    assert_eq!(sanitize_basis("idle.png"), "idle");
    assert_eq!(sanitize_basis("no_extension"), "no_extension");
    assert_eq!(sanitize_basis("nested\\path.png"), "nested_path");
}
