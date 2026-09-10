use super::*;
use acacia_script_rs::run_native_update;
use std::{cell::RefCell, rc::Rc};

struct EditorCase;
impl ScriptTest for EditorCase {
    fn before_each(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        test.editor_route("prepare", 0.into())?;
        Ok(())
    }
    fn resume(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        let response = test.editor_route("body", 1.into())?;
        assert_eq!(response, 2);
        Ok(TestStep::WaitFrames(10))
    }
    fn after_each(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        assert!(cx.is_alive(cx.entity()));
        test.editor_route("cleanup", 2.into())?;
        Ok(())
    }
}

#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static EDITOR_CASE: fn() -> TestRegistration = || {
    let mut descriptor = registration().descriptor;
    descriptor.id = "editor::scoped".into();
    TestRegistration {
        descriptor,
        create: || Box::new(EditorCase),
    }
};

#[test]
fn editor_transport_lives_through_scoped_cleanup_and_cannot_be_installed_after_start() {
    let (mut world, registry, driver) = execution::setup("editor::scoped");
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = calls.clone();
    let owned = Rc::new(());
    let weak = Rc::downgrade(&owned);
    install_editor_host(Rc::new(move |api, arguments| {
        let _keep_alive = &owned;
        recorded.borrow_mut().push(api.to_owned());
        Ok((arguments.as_i64().unwrap() + 1).into())
    }))
    .unwrap();
    run_native_update(&mut world, &registry);
    assert_eq!(*calls.borrow(), ["prepare", "body"]);
    assert_eq!(snapshot().unwrap().status, crate::TestStatus::Running);
    let failure = install_editor_host(Rc::new(|_, _| Ok(serde_json::Value::Null))).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Setup);
    cancel();
    world.despawn(driver);
    assert_eq!(*calls.borrow(), ["prepare", "body", "cleanup"]);
    assert_eq!(snapshot().unwrap().status, crate::TestStatus::Canceled);
    assert!(weak.upgrade().is_some());
    clear().unwrap();
    assert!(weak.upgrade().is_none());
    let failure = TestContext::default()
        .editor_route("body", serde_json::Value::Null)
        .unwrap_err();
    assert_eq!(failure.kind, FailureKind::Capability);
}
