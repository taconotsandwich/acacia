use super::*;
use crate::spec;

#[test]
fn write_dynamic_resize_divides_by_svt_denominator() {
    let spec = spec::checked_in_specs()
        .into_iter()
        .find(|candidate| candidate.video.dynamic_resize.is_some())
        .expect("checked-in matrix has a dynamic resize fixture");
    let mut json = String::new();

    write_dynamic_resize(&mut json, &spec);

    assert!(json.contains("\"event_frame\": 1"), "{json}");
    assert!(json.contains("\"coded_dimensions_after_event\": [64, 64]"), "{json}");
}

#[test]
fn number_array_formats_comma_separated_values() {
    assert_eq!(number_array(&[]), "[]");
    assert_eq!(number_array(&[0, 20, 50]), "[0, 20, 50]");
}
