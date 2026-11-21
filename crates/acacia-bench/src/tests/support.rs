use acacia_bench::registry::{BenchmarkRegistry, Metric, MetricTable};
use std::sync::OnceLock;
fn metrics() -> &'static MetricTable {
    static METRICS: OnceLock<MetricTable> = OnceLock::new();
    METRICS.get_or_init(|| {
        let document: toml::Value =
            toml::from_str(include_str!("../../../../benchmarks.toml")).unwrap();
        document["metrics"].clone().try_into().unwrap()
    })
}
pub(crate) fn metric(id: &str) -> Metric {
    Metric::from(id).resolve(metrics()).unwrap()
}
pub(crate) fn registry_text(text: &str) -> Result<String, String> {
    let mut document: toml::Value = toml::from_str(text).map_err(|error| error.to_string())?;
    if document.get("metrics").is_none() {
        document
            .as_table_mut()
            .ok_or("registry is not a table")?
            .insert(
                "metrics".into(),
                toml::Value::try_from(metrics()).map_err(|error| error.to_string())?,
            );
    }
    toml::to_string(&document).map_err(|error| error.to_string())
}

pub(crate) fn registry(text: &str) -> Result<BenchmarkRegistry, String> {
    BenchmarkRegistry::parse(&registry_text(text)?)
}
