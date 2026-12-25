//! C# editor code that awaits resumes on the session thread, at a tick,
//! posted work a tick leaves due has the next tick come at once, and loaded
//! code keeps the session ticking only while it has work for a tick.

use super::*;
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, EditorCodeTick, ExtensionProvider, LoadedEditorDeclarations,
    fixture::{MANAGED_TEST_LOCK, build_fixture_assembly, managed_editor_dir},
};

const AWAITING_COMMAND: &str = "fixture.awaiting";

/// A command that awaits, then reads the editor, and writes what it read or
/// why it could not.
const AWAITING_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
public static class AwaitingCommand
{
    [OnCodeInitializing]
    private static void Register() => EditorCommands.Register(
        new CommandDescriptor("fixture.awaiting", "Awaiting", "Fixture", ""), _ => Run());
    private static async void Run()
    {
        string state;
        try
        {
            await System.Threading.Tasks.Task.Yield();
            state = EditorApplication.PlayModeState.ToString();
        }
        catch (System.Exception error)
        {
            state = error.Message;
        }
        System.IO.File.WriteAllText(MARKER, state);
    }
}
"#;

#[test]
fn a_command_that_awaits_resumes_on_the_session_thread_and_reaches_the_editor() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("resumed.txt");
    let source = AWAITING_SOURCE.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap());
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("Awaiting.cs", &source)]);
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    // The editor code loads on the session thread, which owns it from then on.
    handle
        .with_services(move |services| {
            let declarations = CoreClrDeclarationProducer
                .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
                .map_err(|error| error.to_string())?;
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    declarations,
                    ExtensionProvider::CoreClr,
                ))
                .map_err(|error| error.to_string())?;
            services
                .execute_extension_command(AWAITING_COMMAND)
                .map_err(|error| error.to_string())
        })
        .expect("the session thread answers")
        .expect("the awaiting command starts");
    let _wakes = watched(&handle);
    let started = Instant::now();
    let mut resumed = String::new();
    while resumed.is_empty() && started.elapsed() < HANDOFF_TIMEOUT {
        std::thread::sleep(TICK);
        resumed = std::fs::read_to_string(&marker).unwrap_or_default();
    }
    assert_eq!(resumed, "Edit", "the command resumes where it can call the editor");
    thread.stop().unwrap();
}

#[test]
fn a_tick_that_leaves_editor_code_work_due_has_the_next_tick_due_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let mut pump = Pump::new(Arc::new(SessionFeed::default()), session.snapshot_handle());
    pump.run_frames(Duration::from_secs(3600), Waker::from(Arc::new(Wakes::default())));
    let left = |editor_code| {
        Some(Tick {
            editor_code,
            ..tick(frame()).unwrap()
        })
    };
    pump.ticked(tick(frame()), None);
    assert!(!pump.tick_due(), "an ordinary tick waits out the interval");

    pump.ticked(
        left(EditorCodeTick {
            ran: true,
            updates_subscribed: true,
            work_due: false,
        }),
        None,
    );
    assert!(!pump.tick_due(), "an update handler runs at the frame interval");

    pump.ticked(
        left(EditorCodeTick {
            ran: true,
            updates_subscribed: false,
            work_due: true,
        }),
        None,
    );
    assert!(pump.tick_due(), "posted work still due ticks again at once");

    pump.ticked(tick(frame()), None);
    assert!(!pump.tick_due(), "once that work ran the interval applies again");
}

/// Menu items that add and remove an `EditorApplication.Update` handler, and
/// one that posts an item to the editor thread.
const QUEUING_SOURCE: &str = r#"
using Acacia.Editor;

public static class Queuing
{
    private static void Update() { }

    [MenuItem("Fixture/Subscribe")]
    private static void Subscribe() => EditorApplication.Update += Update;

    [MenuItem("Fixture/Unsubscribe")]
    private static void Unsubscribe() => EditorApplication.Update -= Update;

    [MenuItem("Fixture/Post")]
    private static void Post() => System.Threading.SynchronizationContext.Current!.Post(_ => { }, null);
}
"#;

#[test]
fn editor_code_keeps_the_session_ticking_only_while_it_has_work_for_a_tick() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &[("Queuing.cs", QUEUING_SOURCE)]);
    let temp = tempfile::tempdir().unwrap();
    let mut state = rest::live_state(&temp);
    let services = state.services().unwrap().clone();
    let declarations = CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    services
        .install_extensions(LoadedEditorDeclarations::from_provider(
            declarations,
            ExtensionProvider::CoreClr,
        ))
        .unwrap();
    let snapshots = rest::published_by(&state);
    // A served message publishes what it changed before the next tick.
    let run = |command: &str| {
        services.execute_extension_command(command).unwrap();
        services.session().borrow().publish_snapshot();
    };
    let (rested, at) = rest::tick_to_rest(&mut state, &snapshots, Instant::now());
    assert_eq!(
        rested.editor_code,
        EditorCodeTick::default(),
        "loaded code with nothing queued leaves the session at rest"
    );

    run("menu:Fixture/Subscribe");
    let mut now = at + TICK;
    for _ in 0..3 {
        let tick = state.tick_at(&snapshots.read().snapshot, now).unwrap();
        assert!(tick.editor_code.updates_subscribed);
        assert_eq!(tick.due, Some(now), "an update handler runs at every tick");
        now += TICK;
    }
    run("menu:Fixture/Unsubscribe");
    let (rested, at) = rest::tick_to_rest(&mut state, &snapshots, now);
    assert!(!rested.editor_code.updates_subscribed);

    run("menu:Fixture/Post");
    let now = at + TICK;
    let ran = state.tick_at(&snapshots.read().snapshot, now).unwrap();
    assert!(ran.editor_code.ran, "the posted item ran");
    assert_eq!(
        ran.due,
        Some(now),
        "a tick in which the code ran is followed by another"
    );
    let (rested, _) = rest::tick_to_rest(&mut state, &snapshots, now + TICK);
    assert!(
        !rested.editor_code.ran,
        "the session came to rest on a tick that ran no code"
    );
}
