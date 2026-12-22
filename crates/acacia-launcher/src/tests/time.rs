use super::*;

/// The epoch, a leap day, and the last second of a year.
const TIMES: [u64; 3] = [0, 951_782_400, 1_798_761_599];

#[test]
fn a_file_stamp_is_the_utc_time() {
    assert_eq!(
        TIMES.map(file_stamp),
        ["19700101-000000", "20000229-000000", "20261231-235959"]
    );
}

#[test]
fn an_iso_8601_time_names_utc() {
    assert_eq!(
        TIMES.map(iso_8601),
        [
            "1970-01-01T00:00:00+00:00",
            "2000-02-29T00:00:00+00:00",
            "2026-12-31T23:59:59+00:00"
        ]
    );
}
