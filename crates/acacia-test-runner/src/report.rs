use std::path::{Path, PathBuf};

use acacia_test::TestResult;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TestRunReport {
    pub run_id: String,
    pub discovered: usize,
    pub results: Vec<TestResult>,
    pub artifact_root: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_coverage: Option<crate::ContractCoverageReport>,
}

impl TestRunReport {
    pub fn status(&self) -> acacia_test::TestStatus {
        use acacia_test::TestStatus;
        if self.passed() {
            return TestStatus::Passed;
        }
        let coverage_failed = self
            .contract_coverage
            .as_ref()
            .is_some_and(|coverage| coverage.require_coverage().is_err());
        if !coverage_failed
            && self
                .results
                .iter()
                .any(|result| result.status == TestStatus::Canceled)
            && self.results.iter().all(|result| {
                result.passed()
                    || (result.status == TestStatus::Canceled
                        && result
                            .failures
                            .iter()
                            .all(|failure| failure.kind == acacia_test::FailureKind::Canceled))
            })
        {
            TestStatus::Canceled
        } else {
            TestStatus::Failed
        }
    }

    pub fn passed(&self) -> bool {
        !self.results.is_empty()
            && self.results.iter().all(TestResult::passed)
            && self
                .contract_coverage
                .as_ref()
                .is_none_or(|coverage| coverage.require_coverage().is_ok())
    }
}

pub fn write_json(report: &TestRunReport, path: &Path) -> Result<(), std::io::Error> {
    let bytes = serde_json::to_vec_pretty(report).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

pub fn write_junit(report: &TestRunReport, path: &Path) -> Result<(), std::io::Error> {
    let coverage_failure = report
        .contract_coverage
        .as_ref()
        .and_then(|coverage| coverage.require_coverage().err());
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuite name=\"Acacia\" tests=\"{}\" failures=\"{}\">\n",
        report.results.len() + usize::from(report.contract_coverage.is_some()),
        report
            .results
            .iter()
            .filter(|result| !result.passed())
            .count()
            + usize::from(coverage_failure.is_some())
    );
    for result in &report.results {
        xml.push_str(&format!(
            "  <testcase name=\"{}\" classname=\"{}\" time=\"{}\">\n",
            escape(&result.descriptor.name),
            escape(&result.descriptor.id),
            result.elapsed_ms as f64 / 1000.0
        ));
        if !result.passed() {
            let message = result
                .failures
                .iter()
                .map(|failure| failure.message.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            let message = if message.is_empty() {
                format!("test ended with status {:?}", result.status)
            } else {
                message
            };
            xml.push_str(&format!(
                "    <failure message=\"{}\">{}</failure>\n",
                escape(&message),
                escape(&format!("{:?}", result.failures))
            ));
        }
        xml.push_str("  </testcase>\n");
    }
    if report.contract_coverage.is_some() {
        xml.push_str(
            "  <testcase name=\"required-contract-coverage\" classname=\"acacia.contracts\">\n",
        );
        if let Some(failure) = coverage_failure {
            xml.push_str(&format!(
                "    <failure message=\"{}\" />\n",
                escape(&failure.message)
            ));
        }
        xml.push_str("  </testcase>\n");
    }
    xml.push_str("</testsuite>\n");
    std::fs::write(path, xml)
}

fn escape(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\t'
            | '\r'
            | '\n'
            | '\u{20}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}'
            | '\u{10000}'..='\u{10ffff}' => character,
            _ => '\u{fffd}',
        })
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
