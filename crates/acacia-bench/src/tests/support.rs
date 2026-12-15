use acacia_bench::registry::{BenchmarkRegistry, Metric, MetricTable};
use std::sync::OnceLock;
fn metrics() -> &'static MetricTable {
    static METRICS: OnceLock<MetricTable> = OnceLock::new();
    METRICS.get_or_init(|| {
        BenchmarkRegistry::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .unwrap()
            .metrics
    })
}
pub(crate) fn metric(id: &str) -> Metric {
    Metric::from(id).resolve(metrics()).unwrap()
}
pub(crate) fn registry_text(text: &str) -> Result<String, String> {
    let mut document: toml::Value = toml::from_str(text).map_err(|error| error.to_string())?;
    let table = document.as_table_mut().ok_or("registry is not a table")?;
    table.insert(
        "schema_version".into(),
        i64::from(acacia_bench::registry::BENCHMARK_MANIFEST_SCHEMA).into(),
    );
    if table.get("metrics").is_none() {
        table.insert(
            "metrics".into(),
            toml::Value::try_from(metrics()).map_err(|error| error.to_string())?,
        );
    }
    toml::to_string(&document).map_err(|error| error.to_string())
}

pub(crate) fn registry(text: &str) -> Result<BenchmarkRegistry, String> {
    BenchmarkRegistry::parse(&registry_text(text)?).map_err(|error| error.to_string())
}
