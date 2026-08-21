use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const SUMMARY_FILE: &str = "summary.tsv";
const BUNDLE_FILES_FILE: &str = "bundle-files.tsv";
const CRATE_CONTRIBUTIONS_FILE: &str = "crate-contributions.tsv";

pub(super) fn write(baseline: &Path, current: &Path) -> Result<PathBuf, String> {
    if !baseline.is_absolute() {
        return Err(format!(
            "baseline measurement directory must be absolute: {}",
            baseline.display()
        ));
    }
    let baseline = MeasurementReports::load(baseline)?;
    let current_reports = MeasurementReports::load(current)?;
    let report = render(&baseline, &current_reports);
    let path = current.join("comparison.tsv");
    fs::write(&path, report)
        .map_err(|error| format!("write bundle comparison {}: {error}", path.display()))?;
    Ok(path)
}

struct MeasurementReports {
    metrics: BTreeMap<String, u64>,
    files: BTreeMap<String, u64>,
    crates: BTreeMap<String, u64>,
}

impl MeasurementReports {
    fn load(directory: &Path) -> Result<Self, String> {
        if !directory.is_dir() {
            return Err(format!(
                "measurement directory does not exist: {}",
                directory.display()
            ));
        }
        Ok(Self {
            metrics: read_two_column_tsv(&directory.join(SUMMARY_FILE), ("metric", "value"))?,
            files: read_two_column_tsv(&directory.join(BUNDLE_FILES_FILE), ("path", "bytes"))?,
            crates: read_two_column_tsv(
                &directory.join(CRATE_CONTRIBUTIONS_FILE),
                ("crate", "text-bytes"),
            )?,
        })
    }
}

fn read_two_column_tsv(
    path: &Path,
    expected_header: (&str, &str),
) -> Result<BTreeMap<String, u64>, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("read measurement report {}: {error}", path.display()))?;
    let mut lines = text.lines();
    let expected = format!("{}\t{}", expected_header.0, expected_header.1);
    if lines.next() != Some(expected.as_str()) {
        return Err(format!(
            "measurement report {} does not start with {expected:?}",
            path.display()
        ));
    }
    let mut values = BTreeMap::new();
    for (index, line) in lines.enumerate() {
        let line_number = index + 2;
        let (name, raw_value) = line.split_once('\t').ok_or_else(|| {
            format!(
                "measurement report {} line {line_number} is not two-column TSV",
                path.display()
            )
        })?;
        if name.is_empty() || raw_value.contains('\t') {
            return Err(format!(
                "measurement report {} line {line_number} is not two-column TSV",
                path.display()
            ));
        }
        let value = raw_value.parse::<u64>().map_err(|error| {
            format!(
                "measurement report {} line {line_number} has invalid value {raw_value:?}: {error}",
                path.display()
            )
        })?;
        if values.insert(name.to_string(), value).is_some() {
            return Err(format!(
                "measurement report {} repeats key {name:?}",
                path.display()
            ));
        }
    }
    Ok(values)
}

fn render(baseline: &MeasurementReports, current: &MeasurementReports) -> String {
    let mut output = String::from("kind\titem\tbaseline\tcurrent\tdelta\tdelta-percent\n");
    append_rows(&mut output, "metric", &baseline.metrics, &current.metrics);
    append_rows(&mut output, "file", &baseline.files, &current.files);
    append_rows(&mut output, "crate-text", &baseline.crates, &current.crates);
    output
}

fn append_rows(
    output: &mut String,
    kind: &str,
    baseline: &BTreeMap<String, u64>,
    current: &BTreeMap<String, u64>,
) {
    let keys = baseline
        .keys()
        .chain(current.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    for key in keys {
        let baseline = baseline.get(&key).copied().unwrap_or(0);
        let current = current.get(&key).copied().unwrap_or(0);
        let delta = i128::from(current) - i128::from(baseline);
        output.push_str(kind);
        output.push('\t');
        output.push_str(&key);
        output.push('\t');
        output.push_str(&baseline.to_string());
        output.push('\t');
        output.push_str(&current.to_string());
        output.push('\t');
        output.push_str(&delta.to_string());
        output.push('\t');
        output.push_str(&percent_delta(baseline, current));
        output.push('\n');
    }
}

fn percent_delta(baseline: u64, current: u64) -> String {
    match (baseline, current) {
        (0, 0) => "0.000000".to_string(),
        (0, _) => "inf".to_string(),
        _ => {
            let delta = current as f64 - baseline as f64;
            format!("{:.6}", delta / baseline as f64 * 100.0)
        }
    }
}

#[cfg(test)]
#[path = "../../tests/bench/bundle_size/comparison/mod.rs"]
mod tests;
