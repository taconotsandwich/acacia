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
