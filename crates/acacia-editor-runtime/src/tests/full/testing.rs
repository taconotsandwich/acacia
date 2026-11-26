use acacia_script_rs::ScriptCtx;
use acacia_test::{
    TestResult, TestStatus, acacia_test,
    native::{ScriptTest, TestContext, TestStep},
};

use super::*;
use acacia_test::ProjectTestWorker;

#[path = "testing/session.rs"]
mod session_tests;

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[path = "testing/rendering.rs"]
mod rendering_tests;
