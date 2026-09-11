#[path = "platform_conformance/controller.rs"]
mod controller;
#[path = "platform_conformance/fixture.rs"]
mod fixture;
#[path = "platform_conformance/scenarios.rs"]
mod scenarios;

type Scenario = (&'static str, fn(&mut fixture::Fixture));

fn main() {
    let scenarios: [Scenario; 7] = [
        ("geometry and semantics", scenarios::platform_geometry),
        ("IME and clipboard", scenarios::text_and_clipboard),
        ("pointer identity", scenarios::pointers),
        ("focus loss", scenarios::focus_loss),
        ("controller mapping", controller::conformance),
        (
            "navigation and accessibility",
            scenarios::navigation_and_accessibility,
        ),
        ("disposal", scenarios::disposal),
    ];
    let mut failures = 0;
    for scale in [1.0, 2.0] {
        for (name, scenario) in scenarios {
            let result = std::panic::catch_unwind(|| {
                let mut fixture = fixture::Fixture::new(scale);
                scenario(&mut fixture);
            });
            if result.is_ok() {
                println!("PASS: {name} at {scale}x");
            } else {
                failures += 1;
                eprintln!("FAIL: {name} at {scale}x");
            }
        }
    }
    println!("Window and gamepad input was synthetic; no OS window or device was opened.");
    assert_eq!(failures, 0, "platform conformance scenarios failed");
}
