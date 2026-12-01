use crate::field_path::{
    FieldPathSeg::{Index, Key},
    format_field_path, parse_field_path,
};

#[test]
fn parse_field_path_handles_keys_indices_and_nesting() {
    assert_eq!(parse_field_path("mesh"), Some(vec![Key("mesh".into())]));
    assert_eq!(
        parse_field_path("waypoints[2]"),
        Some(vec![Key("waypoints".into()), Index(2)])
    );
    assert_eq!(
        parse_field_path("waypoints[2].speed"),
        Some(vec![Key("waypoints".into()), Index(2), Key("speed".into())])
    );
    assert_eq!(
        parse_field_path("settings.points[0][1]"),
        Some(vec![Key("settings".into()), Key("points".into()), Index(0), Index(1)])
    );
    assert_eq!(
        parse_field_path("a.b.c"),
        Some(vec![Key("a".into()), Key("b".into()), Key("c".into())])
    );
    for bad in ["", "[0]", ".x", "a.", "a..b", "a[x]", "a[1", "a[0]b", " a", "a ", "a]b"] {
        assert_eq!(parse_field_path(bad), None, "{bad:?} should not parse");
    }
}

#[test]
fn format_field_path_round_trips_parsed_paths() {
    for raw in ["mesh", "waypoints[2]", "waypoints[2].speed", "settings.points[0][1]"] {
        let parsed = parse_field_path(raw).unwrap();
        assert_eq!(format_field_path(&parsed), raw);
    }
}
