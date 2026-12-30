//! Engine-internal helpers for test hosts, runners, and engine tests.
//!
//! Not part of the game-facing script surface.

#[cfg(feature = "native")]
use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    ImageTolerance, ImageToleranceError, InputRecording, InputRecordingError, MeasureBudget, MeasureBudgetError,
    MeasureOptions, MeasureOptionsError, RecordedInput, SnapshotTolerance, SnapshotToleranceError, TestCommand,
    TestFailure, TestOptions, TestOptionsError,
};

pub use crate::measure::{AllocationSnapshot, MeasurementWindow};

pub fn validate_measure_options(options: &MeasureOptions) -> Result<(), MeasureOptionsError> {
    options.validate()
}

pub fn validate_measure_budget(budget: &MeasureBudget) -> Result<(), MeasureBudgetError> {
    budget.validate()
}

pub fn mark_counting_allocator_installed() {
    crate::measure::mark_counting_allocator_installed();
}

pub fn is_counting_allocator_installed() -> bool {
    crate::measure::is_counting_allocator_installed()
}

pub fn record_allocation(bytes: usize) {
    crate::measure::record_allocation(bytes);
}

pub fn record_deallocation(bytes: usize) {
    crate::measure::record_deallocation(bytes);
}

pub fn snapshot_allocations() -> AllocationSnapshot {
    crate::measure::snapshot_allocations()
}

pub fn read_peak_rss_bytes() -> u64 {
    crate::measure::read_peak_rss_bytes()
}

pub fn validate_test_options(options: &TestOptions) -> Result<(), TestOptionsError> {
    options.validate()
}

pub fn validate_input_recording(recording: &InputRecording) -> Result<(), InputRecordingError> {
    recording.validate()
}

pub fn validate_input_recording_clock(
    recording: &InputRecording,
    frame_delta: f32,
    fixed_delta: f32,
) -> Result<(), InputRecordingError> {
    recording.validate_clock(frame_delta, fixed_delta)
}

pub fn validate_image_tolerance(tolerance: ImageTolerance) -> Result<(), ImageToleranceError> {
    tolerance.validate()
}

pub fn validate_snapshot_tolerance(tolerance: SnapshotTolerance) -> Result<(), SnapshotToleranceError> {
    tolerance.validate()
}

pub fn recorded_input_command(input: &RecordedInput) -> &TestCommand {
    &input.command
}

pub fn new_recorded_input(frame: u64, command: TestCommand) -> RecordedInput {
    RecordedInput { frame, command }
}

pub fn failure_expected(failure: &TestFailure) -> Option<&Value> {
    failure.expected.as_deref()
}

pub fn failure_actual(failure: &TestFailure) -> Option<&Value> {
    failure.actual.as_deref()
}

pub fn set_failure_expected(failure: &mut TestFailure, value: Option<Value>) {
    failure.expected = value.map(Box::new);
}

pub fn set_failure_actual(failure: &mut TestFailure, value: Option<Value>) {
    failure.actual = value.map(Box::new);
}

#[cfg(feature = "native")]
pub trait TestValueSeal {
    fn to_test_json(&self) -> Result<Value, String>;
}

#[cfg(feature = "native")]
macro_rules! impl_test_value_seal {
    ($($ty:ty),* $(,)?) => {
        $(
            impl TestValueSeal for $ty {
                fn to_test_json(&self) -> Result<Value, String> {
                    serde_json::to_value(self).map_err(|error| error.to_string())
                }
            }
        )*
    };
}

#[cfg(feature = "native")]
impl_test_value_seal!(
    (),
    bool,
    char,
    i8,
    i16,
    i32,
    i64,
    i128,
    isize,
    u8,
    u16,
    u32,
    u64,
    u128,
    usize,
    f32,
    f64,
    str,
    String,
    uuid::Uuid,
);

#[cfg(feature = "native")]
impl<T: TestValueSeal + ?Sized> TestValueSeal for &T {
    fn to_test_json(&self) -> Result<Value, String> {
        (**self).to_test_json()
    }
}

#[cfg(feature = "native")]
impl<T: TestValueSeal> TestValueSeal for Option<T> {
    fn to_test_json(&self) -> Result<Value, String> {
        match self {
            Some(value) => value.to_test_json(),
            None => Ok(Value::Null),
        }
    }
}

#[cfg(feature = "native")]
impl<T: TestValueSeal> TestValueSeal for [T] {
    fn to_test_json(&self) -> Result<Value, String> {
        self.iter()
            .map(TestValueSeal::to_test_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }
}

#[cfg(feature = "native")]
impl<T: TestValueSeal, const N: usize> TestValueSeal for [T; N] {
    fn to_test_json(&self) -> Result<Value, String> {
        self.as_slice().to_test_json()
    }
}

#[cfg(feature = "native")]
impl<T: TestValueSeal> TestValueSeal for Vec<T> {
    fn to_test_json(&self) -> Result<Value, String> {
        self.as_slice().to_test_json()
    }
}

#[cfg(feature = "native")]
impl<A: TestValueSeal, B: TestValueSeal> TestValueSeal for (A, B) {
    fn to_test_json(&self) -> Result<Value, String> {
        Ok(Value::Array(vec![self.0.to_test_json()?, self.1.to_test_json()?]))
    }
}

#[cfg(feature = "native")]
impl<A: TestValueSeal, B: TestValueSeal, C: TestValueSeal> TestValueSeal for (A, B, C) {
    fn to_test_json(&self) -> Result<Value, String> {
        Ok(Value::Array(vec![
            self.0.to_test_json()?,
            self.1.to_test_json()?,
            self.2.to_test_json()?,
        ]))
    }
}

#[cfg(feature = "native")]
impl<A: TestValueSeal, B: TestValueSeal, C: TestValueSeal, D: TestValueSeal> TestValueSeal for (A, B, C, D) {
    fn to_test_json(&self) -> Result<Value, String> {
        Ok(Value::Array(vec![
            self.0.to_test_json()?,
            self.1.to_test_json()?,
            self.2.to_test_json()?,
            self.3.to_test_json()?,
        ]))
    }
}

#[cfg(feature = "native")]
impl<V: TestValueSeal> TestValueSeal for BTreeMap<String, V> {
    fn to_test_json(&self) -> Result<Value, String> {
        let mut map = serde_json::Map::with_capacity(self.len());
        for (key, value) in self {
            map.insert(key.clone(), value.to_test_json()?);
        }
        Ok(Value::Object(map))
    }
}

#[cfg(feature = "native")]
impl<V: TestValueSeal> TestValueSeal for BTreeMap<&str, V> {
    fn to_test_json(&self) -> Result<Value, String> {
        let mut map = serde_json::Map::with_capacity(self.len());
        for (key, value) in self {
            map.insert((*key).to_owned(), value.to_test_json()?);
        }
        Ok(Value::Object(map))
    }
}

#[cfg(feature = "native")]
pub fn editor_route(test: &crate::TestContext, api: &str, arguments: Value) -> Result<Value, TestFailure> {
    test.invoke_editor_route(api, arguments)
}

#[cfg(feature = "native")]
pub fn observe_value<T: serde::Serialize>(
    test: &mut crate::TestContext,
    name: impl Into<String>,
    value: T,
) -> Result<(), TestFailure> {
    let value = serde_json::to_value(value).map_err(|error| {
        TestFailure::new(
            crate::FailureKind::Script,
            format!("cannot serialize observation: {error}"),
        )
    })?;
    test.push_observation(name.into(), value);
    Ok(())
}

#[cfg(feature = "native")]
#[track_caller]
pub fn match_snapshot_value<T: serde::Serialize>(
    test: &mut crate::TestContext,
    name: impl Into<String>,
    value: T,
    tolerance: SnapshotTolerance,
) -> Result<(), TestFailure> {
    tolerance
        .validate()
        .map_err(|error| TestFailure::assertion(error.to_string()))?;
    let value = serde_json::to_value(value).map_err(|error| {
        TestFailure::new(
            crate::FailureKind::Script,
            format!("cannot serialize selected state: {error}"),
        )
    })?;
    let caller = std::panic::Location::caller();
    test.push_snapshot(
        name.into(),
        value,
        tolerance,
        crate::SourceLocation {
            file: caller.file().into(),
            line: caller.line(),
        },
    );
    Ok(())
}
