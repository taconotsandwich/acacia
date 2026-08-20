
use super::*;

fn write_reports(directory: &Path, total: u64, file: u64, crate_bytes: u64) {
    fs::create_dir_all(directory).unwrap();
    fs::write(
        directory.join(SUMMARY_FILE),
        format!(
            "metric\tvalue\n\
                 total-bytes\t{total}\n\
                 exe-bytes\t900\n\
                 shader-library-bytes\t100\n\
                 shader-variants\t2\n"
        ),
    )
    .unwrap();
    fs::write(
        directory.join(BUNDLE_FILES_FILE),
        format!("path\tbytes\nContents/MacOS/game\t{file}\n"),
    )
    .unwrap();
    fs::write(
        directory.join(CRATE_CONTRIBUTIONS_FILE),
        format!(
            "crate\ttext-bytes\n\
                 @diagnostic-file\t1200\n\
                 @text-section\t800\n\
                 acacia-render2d\t{crate_bytes}\n"
        ),
    )
    .unwrap();
}

#[test]
fn comparison_emits_deterministic_byte_and_percent_deltas() {
    let root = tempfile::tempdir().unwrap();
    let baseline = root.path().join("baseline");
    let current = root.path().join("current");
    write_reports(&baseline, 1000, 900, 200);
    write_reports(&current, 750, 650, 150);

    let path = write(&baseline, &current).unwrap();
    let report = fs::read_to_string(path).unwrap();
    assert!(report.starts_with("kind\titem\tbaseline\tcurrent\tdelta\tdelta-percent\n"));
    assert!(report.contains("metric\ttotal-bytes\t1000\t750\t-250\t-25.000000\n"));
    assert!(report.contains("file\tContents/MacOS/game\t900\t650\t-250\t-27.777778\n"));
    assert!(report.contains("crate-text\tacacia-render2d\t200\t150\t-50\t-25.000000\n"));
}

#[test]
fn comparison_rejects_ambiguous_and_malformed_inputs() {
    let root = tempfile::tempdir().unwrap();
    let current = root.path().join("current");
    write_reports(&current, 750, 650, 150);
    assert!(write(Path::new("relative"), &current).is_err());

    let baseline = root.path().join("baseline");
    write_reports(&baseline, 1000, 900, 200);
    fs::write(
        baseline.join(SUMMARY_FILE),
        "metric\tvalue\ntotal-bytes\tnot-a-number\n",
    )
    .unwrap();
    assert!(write(&baseline, &current).is_err());
}

#[test]
fn percent_delta_handles_new_and_removed_rows() {
    assert_eq!(percent_delta(0, 7), "inf");
    assert_eq!(percent_delta(7, 0), "-100.000000");
    assert_eq!(percent_delta(0, 0), "0.000000");
}
