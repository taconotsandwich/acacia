use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_app::app::ApplicationFocusEvent;
use acacia_script_fields::PendingScriptFields;
use acacia_script_rs::script::{Events, ScriptCtx, Update, script};

use super::{author, fixture_app, run_native_boot_attach, wire_native_rust_scripts};

static HEARD: AtomicUsize = AtomicUsize::new(0);

/// An exclusive script that publishes one engine event on its first update.
#[script]
#[derive(Clone, Default)]
struct FocusHerald {
    sent: bool,
}

impl Update for FocusHerald {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        if !self.sent {
            Events::send(ctx, ApplicationFocusEvent { focused: false });
            self.sent = true;
        }
    }
}

/// A declared script that counts the unfocus events it reads.
#[script(access(event_read(ApplicationFocusEvent)))]
#[derive(Clone, Default)]
struct FocusListener;

impl Update for FocusListener {
    fn update(&mut self, ctx: &mut ScriptCtx) {
        let heard = Events::read::<ApplicationFocusEvent>(ctx)
            .iter()
            .filter(|event| !event.focused)
            .count();
        HEARD.fetch_add(heard, Ordering::SeqCst);
    }
}

/// A script's send lands in the world's own ECS queue: no reader sees it in the
/// frame it was sent, and the next frame's swap hands it to every reader, a
/// declared script and the world alike.
#[test]
fn a_sent_event_reaches_scripts_and_the_world_after_the_next_swap() {
    HEARD.store(0, Ordering::SeqCst);
    let mut app = fixture_app();
    wire_native_rust_scripts(&mut app).expect("the focus event resolves on the event allowlist");
    PendingScriptFields::register(&mut app.world);
    author(&mut app, "acacia_runtime::FocusHerald", &[]);
    author(&mut app, "acacia_runtime::FocusListener", &[]);
    run_native_boot_attach(&mut app).expect("both scripts attach");

    app.run_once();
    assert_eq!(
        HEARD.load(Ordering::SeqCst),
        0,
        "a send is not readable in its own frame"
    );
    assert!(
        app.world
            .read_events::<ApplicationFocusEvent>()
            .expect("the app registers the focus event")
            .is_empty()
    );

    app.update();
    assert_eq!(HEARD.load(Ordering::SeqCst), 1, "the next frame delivers the send once");
    let world_sees: Vec<ApplicationFocusEvent> = app
        .world
        .read_events::<ApplicationFocusEvent>()
        .expect("the app registers the focus event")
        .to_vec();
    assert_eq!(world_sees, vec![ApplicationFocusEvent { focused: false }]);

    app.update();
    assert_eq!(
        HEARD.load(Ordering::SeqCst),
        1,
        "the herald sends once and the batch retires"
    );
}
