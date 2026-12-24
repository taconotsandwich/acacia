//! C# editor code that awaits resumes on the session thread, at a tick, and
//! posted work a tick leaves due has the next tick come at once.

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
