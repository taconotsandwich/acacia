use std::time::Duration;

use super::{HostPlatform, Step, UiPlatform};

include!("verify_steps/baseline.rs");
include!("verify_steps/editor.rs");
include!("verify_steps/platform.rs");
include!("verify_steps/isolation.rs");
include!("verify_steps/release.rs");
include!("verify_steps/quality.rs");
