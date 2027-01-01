//! What a tick of the C# editor code tells the session thread.

use super::declaration_differential::{MANAGED_TEST_LOCK, managed_editor_dir};
use super::*;
use crate::test_support::managed_editor::build_fixture_assembly;

/// Menu items that add and remove an `EditorApplication.Update` handler, and
/// one that posts 100 items to the editor thread.
const TICKING_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

public static class Ticking
{
    private static void Update() { }

    [MenuItem("Fixture/Subscribe")]
    private static void Subscribe() => EditorApplication.Update += Update;

    [MenuItem("Fixture/Unsubscribe")]
    private static void Unsubscribe() => EditorApplication.Update -= Update;

    [MenuItem("Fixture/Flood")]
    private static void Flood()
    {
        var context = System.Threading.SynchronizationContext.Current!;
        for (var item = 0; item < 100; item++)
            context.Post(_ => { }, null);
    }
}
"#;

fn ticked(ran: bool, updates_subscribed: bool, work_due: bool) -> EditorCodeTick {
    EditorCodeTick {
        ran,
        updates_subscribed,
        work_due,
    }
}

#[test]
fn a_tick_answer_carries_how_many_ran_above_its_two_flags() {
    assert_eq!(EditorCodeTick::decode(0), ticked(false, false, false));
    assert_eq!(EditorCodeTick::decode(1), ticked(false, true, false));
    assert_eq!(EditorCodeTick::decode(2), ticked(false, false, true));
    assert_eq!(EditorCodeTick::decode(1 << 2), ticked(true, false, false));
    assert_eq!(EditorCodeTick::decode((64 << 2) | 3), ticked(true, true, true));
}

#[test]
fn a_tick_says_whether_an_update_handler_is_subscribed_and_work_is_still_due() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), TICKING_SOURCE);
    CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    assert_eq!(tick_session().unwrap(), ticked(false, false, false), "nothing to run");

    execute_command("menu:Fixture/Subscribe").unwrap();
    assert_eq!(
        tick_session().unwrap(),
        ticked(false, true, false),
        "an update handler alone does not count in ran"
    );
    execute_command("menu:Fixture/Unsubscribe").unwrap();
    assert_eq!(
        tick_session().unwrap(),
        ticked(false, false, false),
        "no handler is left"
    );

    execute_command("menu:Fixture/Flood").unwrap();
    assert_eq!(tick_session().unwrap(), ticked(true, false, true), "64 of the 100 ran");
    assert_eq!(tick_session().unwrap(), ticked(true, false, false), "the last 36 ran");

    execute_command("menu:Fixture/Subscribe").unwrap();
    assert!(tick_session().unwrap().updates_subscribed);
    shutdown_startup_session().unwrap();
    assert_eq!(
        tick_session().unwrap(),
        ticked(false, false, false),
        "the unloaded code has no handler"
    );
}

/// Counts the times it was woken.
#[derive(Default)]
struct Wakes(std::sync::atomic::AtomicUsize);

impl std::task::Wake for Wakes {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Wakes {
    fn count(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[test]
fn code_that_queues_work_for_a_tick_wakes_the_thread_that_loaded_it() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let wakes = std::sync::Arc::new(Wakes::default());
    live_host::set_session_waker(std::task::Waker::from(wakes.clone()));
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), TICKING_SOURCE);
    CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();
    let loaded = wakes.count();

    execute_command("menu:Fixture/Subscribe").unwrap();
    assert_eq!(wakes.count(), loaded + 1, "an added update handler asks for a tick");
    execute_command("menu:Fixture/Unsubscribe").unwrap();
    assert_eq!(wakes.count(), loaded + 1, "a removed one leaves nothing to run");

    execute_command("menu:Fixture/Flood").unwrap();
    assert_eq!(wakes.count(), loaded + 101, "each of the 100 posted items asks");
    tick_session().unwrap();
    tick_session().unwrap();
    assert_eq!(wakes.count(), loaded + 101, "a tick that runs them queues nothing");

    shutdown_startup_session().unwrap();
}

const REFRESH_WRITE_SOURCE: &str = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;

[EditorWindow("fixture.refresh-window", DisplayName = "Refresh Window")]
public sealed class RefreshWindow : EditorWindow
{
    internal static RefreshWindow? Current;
    protected override void OnEnable() => Current = this;

    [MenuItem("Fixture/RepaintWindow")]
    private static void RepaintWindow() => Current?.Repaint();
}
"#;

#[test]
fn csharp_served_write_sets_refresh_flag_and_wakes_the_session_thread() {
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let wakes = std::sync::Arc::new(Wakes::default());
    live_host::set_session_waker(std::task::Waker::from(wakes.clone()));
    let fixture = tempfile::tempdir().unwrap();
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), REFRESH_WRITE_SOURCE);
    CoreClrDeclarationProducer
        .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
        .unwrap();

    open_window("fixture.refresh-window").unwrap();
    let _ = live_host::take_managed_refresh();
    let before = wakes.count();

    execute_command("menu:Fixture/RepaintWindow").unwrap();
    assert!(
        live_host::take_managed_refresh(),
        "window.Repaint sets the session refresh flag"
    );
    assert!(!live_host::take_managed_refresh(), "taking the refresh flag clears it");
    assert_eq!(
        wakes.count(),
        before + 1,
        "window.Repaint wakes the sleeping session thread"
    );

    shutdown_startup_session().unwrap();
}
