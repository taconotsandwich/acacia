#[test]
fn grid_tracks_enforce_function_grammar_and_automatic_repeat_constraints() {
    let row = crate::property::registry::descriptor_by_name("grid-template-columns").unwrap();
    for value in [
        "0 1fr MIN-CONTENT",
        "minmax(20px, 1fr)",
        "fit-content(50%)",
        "repeat(3, 20px 1fr)",
        "repeat(10000, 1px)",
        "repeat(auto-fit, minmax(20px, 1fr))",
        "20px repeat(auto-fill, minmax(min-content, 25%)) repeat(2, 10px)",
    ] {
        assert!(row.parse_value(value).is_ok(), "{value}");
    }
    for value in [
        "-1px",
        "-1fr",
        "-10%",
        "minmax(1fr, 20px)",
        "minmax(auto, fit-content(20px))",
        "minmax(minmax(0, 1fr), 20px)",
        "fit-content(1fr)",
        "fit-content(-1px)",
        "fit-content(1px, 2px)",
        "repeat(0, 20px)",
        "repeat(1.5, 20px)",
        "repeat(65536, 1px)",
        "repeat(10001, 1px)",
        "1px repeat(10000, 1px)",
        "repeat(65535, 1px 1px)",
        "repeat(2, repeat(2, 1px))",
        "repeat(auto-fill, 1fr)",
        "repeat(auto-fit, fit-content(20px))",
        "1fr repeat(auto-fit, 20px)",
        "repeat(auto-fit, 20px) repeat(auto-fill, 30px)",
        "repeat(2,)",
    ] {
        assert!(row.parse_value(value).is_err(), "{value}");
    }
    let implicit = crate::property::registry::descriptor_by_name("grid-auto-columns").unwrap();
    for value in ["", "none", "repeat(2, 20px)", "repeat(auto-fill, 20px)"] {
        assert!(implicit.parse_value(value).is_err(), "{value}");
    }
    assert!(implicit
        .parse_value("minmax(0, 1fr) fit-content(20px)")
        .is_ok());
}
