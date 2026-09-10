use acacia_script_rs::ScriptCtx;
use acacia_test::{
    acacia_test,
    native::{ScriptTest, TestContext, TestStep},
    TestResult, TestStatus,
};

use super::*;
use acacia_test::ProjectTestWorker;

#[path = "testing/session.rs"]
mod session_tests;
use session_tests::{finish, start};

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[path = "testing/rendering.rs"]
mod rendering_tests;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "testing/ui.rs"]
mod ui_tests;
