//! The game-facing test API, which a game names as `acacia::testing`: the
//! test options and evidence types, and, with `native`, `#[acacia_test]`, the
//! SDK a case is written against and `ScriptHarness`, the world a plain
//! `cargo test` attaches scripts to and drives.

pub use crate::FailureKind;
pub use crate::ImageTolerance;
pub use crate::InputRecording;
pub use crate::InputRecordingError;
pub use crate::MeasureBudget;
pub use crate::MeasureOptions;
pub use crate::Measurement;
pub use crate::RecordedInput;
#[cfg(feature = "native")]
pub use crate::ScriptTest;
pub use crate::SnapshotTolerance;
pub use crate::SourceLocation;
#[cfg(feature = "native")]
pub use crate::TestContext;
pub use crate::TestFailure;
pub use crate::TestGpuAdapter;
pub use crate::TestHost;
pub use crate::TestOptions;
pub use crate::TestPresentation;
#[cfg(feature = "native")]
pub use crate::TestStep;
pub use crate::TestWindow;
pub use crate::UITestKey;
#[cfg(feature = "native")]
pub use crate::native::EventProbe;
#[cfg(feature = "native")]
pub use crate::native::Expect;
#[cfg(feature = "native")]
pub use crate::native::Measure;
#[cfg(feature = "native")]
pub use crate::native::ObservedEvent;
#[cfg(feature = "native")]
pub use crate::native::TestFixture;
#[cfg(feature = "native")]
pub use crate::native::TestInput;
#[cfg(feature = "native")]
pub use crate::native::TestPhase;
#[cfg(feature = "native")]
pub use crate::native::TestUIElement;
#[cfg(feature = "native")]
pub use crate::native::TestUIWindow;
#[cfg(feature = "native")]
pub use crate::native::TestValue;
#[cfg(feature = "native")]
pub use acacia_script_host::test_harness::ScriptHarness;
#[cfg(feature = "native")]
pub use acacia_test_derive::acacia_test;
#[cfg(feature = "native")]
pub use acacia_test_derive::after_each;
#[cfg(feature = "native")]
pub use acacia_test_derive::before_each;
