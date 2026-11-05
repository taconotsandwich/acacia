use super::*;
use crate::session_thread::SessionThread;
use acacia_editor::play::NavBakeReport;
use std::{
    sync::{mpsc, Arc, Mutex},
    task::Waker,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(30);

/// A running session whose bakes last until the test answers them.
struct Bakes {
    owner: SessionThread,
    entered: mpsc::Receiver<()>,
    release: mpsc::Sender<Result<NavBakeReport, String>>,
}

impl Bakes {
    fn start() -> Self {
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel::<Result<NavBakeReport, String>>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let owner = SessionThread::spawn_services(move || {
            let services = fixture();
            services
                .background()
                .set_navmesh_baker(Arc::new(move |_bake| {
                    let _ = entered_tx.send(());
                    release_rx
                        .lock()
                        .unwrap()
                        .recv()
                        .unwrap_or_else(|_| Err("The test ended.".into()))
                }));
            Rc::try_unwrap(services).map_err(|_| "Fixture retained the services".into())
        })
        .unwrap();
        owner
            .handle()
            .run_frames(Duration::from_millis(5), Waker::noop().clone());
        Self {
            owner,
            entered,
            release,
        }
    }

    fn dispatch(&self, api: &str, arguments: Value) -> Value {
        let response = self
            .owner
            .handle()
            .dispatch(acacia_editor_protocol::agentic::request(api, arguments).unwrap());
        assert!(response.is_success(), "{response:?}");
        serde_json::to_value(response.value).unwrap()
    }

    fn bake(&self) -> Value {
        self.dispatch(
            "agentic.run",
            json!({
                "operation":routes::api::AUTHORING_NAVIGATION_BAKE,
                "args":{"vertices":[0.0,0.0,0.0,1.0,0.0,0.0,0.0,0.0,1.0],"indices":[0,2,1]}
            }),
        )["jobId"]
            .clone()
    }

    fn job(&self, id: &Value) -> Value {
        self.dispatch("agentic.observe", json!({"jobId":id}))["job"].clone()
    }

    fn finished(&self, id: &Value) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let job = self.job(id);
            if !matches!(job["status"].as_str(), Some("queued" | "running")) {
                return job;
            }
            assert!(Instant::now() < deadline, "{job}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn report() -> NavBakeReport {
    NavBakeReport {
        polygon_count: 3,
        vertex_count: 5,
        bounds_min: [0.0; 3],
        bounds_max: [1.0; 3],
    }
}

#[test]
fn a_bake_leaves_the_session_free_and_reports_through_its_job() {
    let bakes = Bakes::start();
    let id = bakes.bake();
    bakes.entered.recv_timeout(WAIT).unwrap();
    assert_eq!(bakes.job(&id)["status"], "running");
    // The session answers something else while the bake holds.
    bakes.dispatch("agentic.list", json!({"query":"fixture"}));

    bakes.release.send(Ok(report())).unwrap();
    let job = bakes.finished(&id);
    assert_eq!(job["status"], "succeeded", "{job}");
    let value = &job["result"]["value"];
    assert_eq!(value["result"]["polygonCount"], 3, "{job}");
    assert_eq!(
        value["message"],
        "Baked a navmesh of 3 polygons and 5 vertices."
    );
    bakes.owner.stop().unwrap();
}

#[test]
fn a_failed_bake_fails_the_invocation_with_the_reason() {
    let bakes = Bakes::start();
    let id = bakes.bake();
    bakes.entered.recv_timeout(WAIT).unwrap();
    bakes
        .release
        .send(Err("Malformed geometry.".into()))
        .unwrap();
    let job = bakes.finished(&id);
    assert_eq!(job["status"], "failed", "{job}");
    assert_eq!(job["result"]["error"]["message"], "Malformed geometry.");
    bakes.owner.stop().unwrap();
}

#[test]
fn bakes_run_one_at_a_time_and_cancel_running_or_waiting() {
    let bakes = Bakes::start();
    let first = bakes.bake();
    bakes.entered.recv_timeout(WAIT).unwrap();
    let waiting = bakes.bake();
    let last = bakes.bake();
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        bakes.entered.try_recv().is_err(),
        "a second bake started beside the first"
    );

    bakes.dispatch(
        "agentic.run",
        json!({"operation":"jobs.cancel","args":{"jobId":waiting}}),
    );
    assert_eq!(bakes.finished(&waiting)["status"], "cancelled");

    // The running bake's answer stops mattering at once, and the next one starts.
    bakes.dispatch(
        "agentic.run",
        json!({"operation":"jobs.cancel","args":{"jobId":first}}),
    );
    assert_eq!(bakes.finished(&first)["status"], "cancelled");
    bakes.release.send(Ok(report())).unwrap();
    bakes.entered.recv_timeout(WAIT).unwrap();
    bakes.release.send(Ok(report())).unwrap();
    assert_eq!(bakes.finished(&last)["status"], "succeeded");
    bakes.owner.stop().unwrap();
}
