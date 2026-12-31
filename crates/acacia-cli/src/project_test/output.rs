use std::io::{self, Write};

use acacia_test::{TestDescriptor, TestEvent, TestFailure, TestOptions, TestStatus};
use acacia_test_runner::TestRunReport;
use serde::Serialize;

use super::OutputFormat;

pub(super) fn list(output: &mut impl Write, format: OutputFormat, tests: &[TestDescriptor]) -> io::Result<()> {
    match format {
        OutputFormat::Human => {
            for test in tests {
                write!(
                    output,
                    "{}\t{}\t{:?}\t{}",
                    test.id,
                    test.name,
                    test.language,
                    test.options.tags.join(",")
                )?;
                let TestOptions { plan, instance, .. } = &test.options;
                if !plan.is_empty() {
                    write!(output, "\tplan {plan}, instance {instance}")?;
                }
                writeln!(output)?;
            }
            writeln!(output, "{} tests", tests.len())
        }
        OutputFormat::Json => json(output, tests, true),
        OutputFormat::Jsonl => {
            for test in tests {
                json(output, test, false)?;
            }
            Ok(())
        }
    }
}

pub(super) fn event(output: &mut impl Write, format: OutputFormat, event: &TestEvent) -> io::Result<()> {
    match format {
        OutputFormat::Jsonl => json(output, event, false)?,
        OutputFormat::Human => match event {
            TestEvent::RunStarted { run_id } => writeln!(output, "Run {run_id}")?,
            TestEvent::Started { id } => writeln!(output, "RUN  {id}")?,
            TestEvent::Log {
                id,
                frame,
                level,
                message,
            } => {
                writeln!(output, "{id} frame {frame} [{level}] {message}")?;
            }
            TestEvent::Finished { result } => {
                let status = if result.passed() {
                    "PASS"
                } else if result.status == TestStatus::Canceled
                    && result
                        .failures
                        .iter()
                        .all(|failure| failure.kind == acacia_test::FailureKind::Canceled)
                {
                    "CANCEL"
                } else {
                    "FAIL"
                };
                writeln!(
                    output,
                    "{status} {} ({} frames, {} fixed ticks, {} ms)",
                    result.descriptor.id, result.frames, result.fixed_ticks, result.elapsed_ms
                )?;
                for measurement in &result.measurements {
                    write!(
                        output,
                        "  measure {}: median {:.2} ms, p95 {:.2} ms",
                        measurement.name, measurement.median_frame_ms, measurement.p95_frame_ms
                    )?;
                    if let (Some(allocs), Some(bytes)) =
                        (measurement.allocations_per_frame, measurement.allocated_bytes_per_frame)
                    {
                        write!(output, ", {allocs} allocs/frame ({bytes} B/frame)")?;
                    }
                    if let Some(rss_growth) = measurement.peak_rss_growth_bytes {
                        write!(output, ", peak RSS growth {rss_growth} B")?;
                    }
                    write!(output, " ({} frames)", measurement.sample_frames)?;
                    if let Some(managed) = measurement.managed_allocated_bytes_per_frame {
                        write!(output, ", managed {managed} B/frame")?;
                    }
                    writeln!(output)?;
                }
                for failure in &result.failures {
                    writeln!(output, "  {:?}: {}", failure.kind, failure.message)?;
                    if let Some(frame) = failure.frame {
                        write!(output, "    frame {frame}")?;
                        if let Some(tick) = failure.fixed_tick {
                            write!(output, ", fixed tick {tick}")?;
                        }
                        writeln!(output)?;
                    }
                    if let Some(source) = &failure.source {
                        writeln!(output, "    at {}:{}", source.file, source.line)?;
                    }
                    if let Some(expected) = acacia_test::engine::failure_expected(failure) {
                        writeln!(output, "    expected: {expected}")?;
                    }
                    if let Some(actual) = acacia_test::engine::failure_actual(failure) {
                        writeln!(output, "    actual: {actual}")?;
                    }
                }
            }
            TestEvent::Discovered { .. } => {}
            TestEvent::RunFinished { .. } => {}
            TestEvent::RunFailed { failure, .. } => {
                writeln!(output, "FAIL {:?}: {}", failure.kind, failure.message)?;
            }
        },
        OutputFormat::Json => {}
    }
    output.flush()
}

/// The results of a run that another process made, as its last events tell them.
pub(super) fn results(output: &mut impl Write, format: OutputFormat, report: &TestRunReport) -> io::Result<()> {
    let run_id = || report.run_id.clone();
    let finished = report
        .results
        .iter()
        .map(|result| TestEvent::Finished { result: result.clone() });
    std::iter::once(TestEvent::RunStarted { run_id: run_id() })
        .chain(finished)
        .chain(std::iter::once(TestEvent::RunFinished {
            run_id: run_id(),
            status: report.status(),
        }))
        .try_for_each(|told| event(output, format, &told))
}

pub(super) fn report(output: &mut impl Write, format: OutputFormat, report: &TestRunReport) -> io::Result<()> {
    match format {
        OutputFormat::Human => {
            let passed = report.results.iter().filter(|result| result.passed()).count();
            writeln!(
                output,
                "{passed} passed, {} failed or canceled, {} selected from {} discovered",
                report.results.len() - passed,
                report.results.len(),
                report.discovered
            )?;
            writeln!(output, "Artifacts: {}", report.artifact_root.display())?;
            if let Some(coverage) = &report.contract_coverage {
                writeln!(
                    output,
                    "Contract claims: {} required contracts without passing tests, {} unknown claims",
                    coverage.uncovered_required().len(),
                    coverage.unknown_claims.len()
                )?;
            }
            Ok(())
        }
        OutputFormat::Json => json(output, report, true),
        OutputFormat::Jsonl => Ok(()),
    }
}

pub(super) fn failure(output: &mut impl Write, format: OutputFormat, failure: &TestFailure) -> io::Result<()> {
    if format != OutputFormat::Human {
        json(
            output,
            &serde_json::json!({ "error": failure }),
            format == OutputFormat::Json,
        )?;
    }
    Ok(())
}

fn json(output: &mut impl Write, value: &(impl Serialize + ?Sized), pretty: bool) -> io::Result<()> {
    if pretty {
        serde_json::to_writer_pretty(&mut *output, value)
    } else {
        serde_json::to_writer(&mut *output, value)
    }
    .map_err(|error| io::Error::new(error.io_error_kind().unwrap_or(io::ErrorKind::Other), error))?;
    writeln!(output)
}

pub(super) fn build_result(
    output: &mut impl Write,
    result: &Result<acacia_test_runner::TestImage, TestFailure>,
) -> io::Result<()> {
    json(output, result, false)
}
