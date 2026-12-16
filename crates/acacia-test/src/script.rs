//! Script-facing API re-exports.

pub use crate::InputRecording;
pub use crate::RecordedInput;
#[cfg(feature = "native")]
pub use crate::TestContext;
pub use crate::TestFailure;
pub use crate::TestHost;
pub use crate::TestOptions;
pub use crate::TestPresentation;
#[cfg(feature = "native")]
pub use crate::native::EventProbe;
#[cfg(feature = "native")]
pub use crate::native::Expect;
#[cfg(feature = "native")]
pub use crate::native::ObservedEvent;
#[cfg(feature = "native")]
pub use crate::native::TestInput;
#[cfg(feature = "native")]
pub use crate::native::TestUIElement;
#[cfg(feature = "native")]
pub use crate::native::TestUIWindow;
#[cfg(feature = "native")]
pub use acacia_test_derive::acacia_test;
#[cfg(feature = "native")]
pub use acacia_test_derive::after_each;
#[cfg(feature = "native")]
pub use acacia_test_derive::before_each;
