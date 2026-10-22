use super::*;
use acacia_editor::session::{EditorCommandErrorKind, ScriptChangePolicy};
use std::sync::atomic::Ordering;

#[test]
fn failed_build_preserves_live_scripts_under_each_policy_and_retries_all_failed_work() {
    for native in [false, true] {
        for policy in [
            ScriptChangePolicy::ReloadAndContinue,
            ScriptChangePolicy::ReloadAfterPlay,
            ScriptChangePolicy::StopPlayAndReload,
        ] {
            let mut f = Fixture::with_native(native);
            f.session.borrow_mut().set_script_change_policy(policy);
            f.session.borrow_mut().enter_play_mode().unwrap();
            let mut live = f.session.borrow().play_snapshot().unwrap();
            live.nodes[0].scripts.insert(
                "Game.Counter".into(),
                acacia_binary::Value::Table(acacia_binary::Table::from([(
                    "score".into(),
                    acacia_binary::Value::Integer(42),
                )])),
            );
            f.session.borrow_mut().exit_play_mode().unwrap();
            let backend = Backend {
                live: Some(live.clone()),
                ..Default::default()
            };
            let reloads = backend.reloads.clone();
            f.session
                .borrow_mut()
                .install_play_backend(backend)
                .unwrap();
            f.session.borrow_mut().enter_play_mode().unwrap();
            *f.builder.failure.lock().unwrap() = Some(if native {
                EditorProjectError::RustScriptBuildFailed("fixture compile error".into())
            } else {
                EditorProjectError::DotnetBuildFailed("fixture compile error".into())
            });
            f.save(if native {
                "gameplay/src/lib.rs"
            } else {
                "assets/scripts/csharp/Game.cs"
            });
            f.tick(QUIET);
            f.tick(QUIET);
            assert_eq!(f.builds(), 1);
            f.finish();
            assert!(f.session.borrow().play_backend_active());
            assert_eq!(reloads.load(Ordering::SeqCst), 0);
            assert_eq!(f.session.borrow().play_snapshot().unwrap(), live);
            assert_eq!(f.session.borrow().jobs()[0].status, EditorJobStatus::Failed);
            assert_eq!(
                f.session.borrow().jobs()[0].error_kind,
                Some(EditorCommandErrorKind::ExternalTool)
            );
            assert_eq!(
                f.session
                    .borrow()
                    .snapshot()
                    .console_entries
                    .iter()
                    .filter(
                        |entry| entry.level == acacia_editor::state::ConsoleLevel::Error
                            && entry.message.contains("fixture compile error")
                    )
                    .count(),
                1
            );
            f.tick(QUIET * 2);
            assert_eq!(
                f.builds(),
                1,
                "failure alone must not cause an endless retry loop"
            );
            f.save_script();
            f.tick(QUIET);
            assert_eq!(f.builds(), 2);
            f.finish();
            assert_eq!(*f.builder.requests.lock().unwrap(), [native, native]);
            assert_eq!(
                f.session.borrow().jobs()[1].status,
                EditorJobStatus::Succeeded
            );
            assert_eq!(
                f.session.borrow().play_backend_active(),
                policy != ScriptChangePolicy::StopPlayAndReload
            );
        }
    }
}
