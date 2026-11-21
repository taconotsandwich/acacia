use std::{cell::RefCell, fs::OpenOptions, io::Write, path::Path, sync::Mutex};

thread_local! {
    static CURRENT_CASE: RefCell<String> = const { RefCell::new(String::new()) };
}
static RECORD_WRITER: Mutex<()> = Mutex::new(());

pub fn set_case(id: &str) {
    CURRENT_CASE.with(|case| case.replace(id.to_owned()));
}

pub fn record_measurement(metric: &str, value: f64) {
    let Some(path) = std::env::var_os("ACACIA_BENCH_OUTPUT") else {
        return;
    };
    assert!(value.is_finite() && value >= 0.0, "invalid benchmark value");
    CURRENT_CASE.with(|case| {
        let id = case.borrow();
        assert!(!id.is_empty(), "measurement has no registered case");
        append(
            Path::new(&path),
            &serde_json::json!({"case": *id, "metric": metric, "value": value}),
        );
    });
}

pub fn record_context(key: &str, value: &str) {
    let Some(path) = std::env::var_os("ACACIA_BENCH_OUTPUT") else {
        return;
    };
    append(
        Path::new(&path),
        &serde_json::json!({"context": key, "value": value}),
    );
}

fn append(path: &Path, row: &serde_json::Value) {
    let mut bytes = serde_json::to_vec(row).expect("serialize benchmark record");
    bytes.push(b'\n');
    let _writer = RECORD_WRITER
        .lock()
        .expect("benchmark record writer poisoned");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open benchmark output");
    file.write_all(&bytes)
        .expect("append complete benchmark record");
}
