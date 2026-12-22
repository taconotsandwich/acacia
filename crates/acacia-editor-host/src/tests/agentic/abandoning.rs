use super::*;
use crate::session_thread::SessionThread;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

pub(in crate::agentic) struct Stubbed(pub(in crate::agentic) Rc<dyn AgenticProvider>);

impl AgenticProvider for Stubbed {
    fn call(&self, request: &RouteRequest) -> Result<Value, RouteError> {
        self.0.call(request)
    }
}

/// A tool that never settles until it is abandoned, as a C# task ignoring its
/// token behaves. A Rust future cannot: dropping it stops it.
#[derive(Default)]
struct Stubborn(RefCell<Vec<&'static str>>);

impl AgenticProvider for Stubborn {
    fn call(&self, request: &RouteRequest) -> Result<Value, RouteError> {
        self.0.borrow_mut().push(request.operation());
        Ok(match request {
            RouteRequest::List => json!([{
                "name":"fixture.stubborn",
                "description":"Ignores cancellation.",
                "scope":"session",
                "kind":"mutation",
                "agent":true,
                "inputSchema":{"type":"object"},
                "outputSchema":{"type":"object"}
            }]),
            RouteRequest::Abandon { .. } => json!({
                "status":"complete",
                "outcome":{"error":{"code":"abandoned","message":"Gone"}}
            }),
            _ => json!({"status":"pending"}),
        })
    }
}

fn stubborn_services() -> (Rc<EditorServices>, Rc<Stubborn>) {
    let services = fixture();
    let stub = Rc::new(Stubborn::default());
    *services.agentic_test_provider.borrow_mut() = Some(stub.clone());
    (services, stub)
}

fn run_stubborn(services: &Rc<EditorServices>) -> Value {
    let submitted = invoke(
        services,
        "run",
        json!({"batch":[
            {"operation":"fixture.stubborn"},
            {"operation":"fixture.stubborn"}
        ]}),
    );
    assert!(submitted.is_success(), "{submitted:?}");
    serde_json::to_value(submitted.value).unwrap()
}

fn settled(services: &Rc<EditorServices>, submitted: &Value) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let response = invoke(services, "observe", json!({"jobId":submitted["jobId"]}));
        let job = serde_json::to_value(response.value).unwrap()["job"].clone();
        if !matches!(job["status"].as_str(), Some("queued" | "running")) {
            return job;
        }
        assert!(Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_invocation_that_ignores_cancellation_is_abandoned_after_its_grace() {
    let (services, stub) = stubborn_services();
    let submitted = run_stubborn(&services);
    invoke(
        &services,
        "run",
        json!({"operation":"Acacia.Editor.Session.Jobs.Cancel","args":{"jobId":submitted["jobId"]}}),
    );
    let job = settled(&services, &submitted);
    assert_eq!(job["status"], "abandoned", "{job}");
    assert_eq!(job["result"]["results"][0]["error"]["code"], "abandoned");
    let shown = services.session().borrow().run_jobs()[0].status.clone();
    assert_eq!(shown, acacia_editor::session::EditorJobStatus::Cancelled);

    let asked = stub.0.borrow();
    let started = asked.iter().filter(|name| **name == "routeStart").count();
    assert_eq!(started, 1, "the batch's next step never starts: {asked:?}");
    let cancel = asked.iter().position(|name| *name == "routeCancel");
    let abandon = asked.iter().position(|name| *name == "routeAbandon");
    assert!(cancel.is_some() && cancel < abandon, "{asked:?}");
    drop(asked);
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("ignored cancellation"))
    );
    services.shutdown_with_host();
}

#[test]
fn a_stubborn_handler_holds_a_reload_only_for_its_grace() {
    let (services, _stub) = stubborn_services();
    let submitted = run_stubborn(&services);
    assert!(services.reload_extensions(None).unwrap().is_none());
    assert!(services.take_pending_extension_reload().is_none());
    assert_eq!(settled(&services, &submitted)["status"], "abandoned");
    assert!(services.take_pending_extension_reload().is_some());
    services.shutdown_with_host();
}

#[test]
fn shutting_down_abandons_a_stubborn_handler_at_once() {
    let (services, _stub) = stubborn_services();
    let submitted = run_stubborn(&services);
    services.shutdown_with_host();
    let job = services
        .agentic_board
        .jobs
        .observe(
            ObserveArguments {
                job_id: submitted["jobId"].as_str().map(str::to_owned),
                ..Default::default()
            },
            None,
        )
        .unwrap()["job"]
        .clone();
    assert_eq!(job["status"], "abandoned", "{job}");
}

#[test]
fn a_stubborn_handler_does_not_hold_up_stopping_the_session_thread() {
    let owner = SessionThread::spawn_services(|| {
        let (services, _stub) = stubborn_services();
        run_stubborn(&services);
        Rc::try_unwrap(services).map_err(|_| "Fixture retained the services".into())
    })
    .unwrap();
    owner.stop().unwrap();
}
