use std::path::PathBuf;

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::Entity;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_window::{
    FileDialogFilter, FileDialogOptions, WindowCommand, WindowCommands, WindowError, WindowFileDialogMode,
    WindowFileDialogs, WindowIcons, WindowId, WindowState, Windows,
};

use super::*;

fn harness_with_dialogs(native: bool, with_icon_resolver: bool) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    let state = WindowState::default();
    harness.insert_resource(Windows::from_primary(state.clone()));
    harness.insert_resource(state);
    harness.insert_resource(WindowCommands::default());
    let mut dialogs = WindowFileDialogs::default();
    dialogs.set_native(native);
    harness.insert_resource(dialogs);
    if with_icon_resolver {
        let mut icons = WindowIcons::default();
        icons.enable_resolver();
        harness.insert_resource(icons);
    }
    let node = harness.spawn();
    (harness, node)
}

#[test]
fn open_and_save_file_dialogs_round_trip_and_share_busy_rule() {
    let (mut harness, node) = harness_with_dialogs(true, true);

    let open_task = harness.ctx(node, |ctx| {
        let main = Window::main();
        let options = FileDialogOptions {
            title: Some("Load level".to_owned()),
            filters: vec![FileDialogFilter {
                name: "Levels".to_owned(),
                extensions: vec!["lvl".to_owned(), "*".to_owned()],
            }],
            allow_multiple: true,
            ..FileDialogOptions::default()
        };
        let task = main.open_file_dialog_async(ctx, &options).expect("open dialog");
        assert_eq!(
            main.save_file_dialog_async(ctx, &FileDialogOptions::default()).err(),
            Some(WindowError::FileDialogBusy)
        );
        let asked = ctx.resource_mut::<WindowFileDialogs>().unwrap().take_requests();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].mode, WindowFileDialogMode::Open);
        assert!(asked[0].multiple);
        assert!(ctx.resource_mut::<WindowFileDialogs>().unwrap().finish(
            WindowId::PRIMARY,
            asked[0].id,
            Ok(Some(vec![PathBuf::from("/levels/one.lvl")])),
        ));
        task
    });

    assert_eq!(
        open_task.try_take().ok(),
        Some(Ok(Some(vec!["/levels/one.lvl".to_owned()])))
    );

    let save_task = harness.ctx(node, |ctx| {
        let main = Window::main();
        let task = main
            .save_file_dialog_async(
                ctx,
                &FileDialogOptions {
                    default_name: Some("out.lvl".to_owned()),
                    ..FileDialogOptions::default()
                },
            )
            .expect("save dialog");
        let asked = ctx.resource_mut::<WindowFileDialogs>().unwrap().take_requests();
        assert_eq!(asked[0].mode, WindowFileDialogMode::Save);
        assert!(
            ctx.resource_mut::<WindowFileDialogs>()
                .unwrap()
                .finish(WindowId::PRIMARY, asked[0].id, Ok(None),)
        );
        task
    });
    assert_eq!(save_task.try_take().ok(), Some(Ok(None)));
}

#[test]
fn file_dialog_refuses_bad_filter_unavailable_host_and_closed_window() {
    let (mut harness, node) = harness_with_dialogs(false, false);

    harness.ctx(node, |ctx| {
        let main = Window::main();
        let bad_filter = FileDialogOptions {
            filters: vec![FileDialogFilter {
                name: "Bad".to_owned(),
                extensions: vec![".png".to_owned()],
            }],
            ..FileDialogOptions::default()
        };
        assert!(matches!(
            main.open_file_dialog_async(ctx, &bad_filter),
            Err(WindowError::InvalidFileDialogFilter(_))
        ));
        assert_eq!(
            main.open_file_dialog_async(ctx, &FileDialogOptions::default()).err(),
            Some(WindowError::FileDialogUnavailable)
        );
    });

    let (mut harness, node) = harness_with_dialogs(true, false);
    let task = harness.ctx(node, |ctx| {
        let main = Window::main();
        let task = main
            .open_file_dialog_async(ctx, &FileDialogOptions::default())
            .expect("open dialog");
        ctx.resource_mut::<WindowFileDialogs>()
            .unwrap()
            .remove_window(WindowId::PRIMARY);
        task
    });
    assert_eq!(
        task.try_take().ok(),
        Some(Err(WindowError::UnknownWindow(WindowId::PRIMARY)))
    );
}

#[test]
fn keep_screen_awake_and_set_icon_follow_window_contracts() {
    let (mut harness, node) = harness_with_dialogs(true, false);

    harness.ctx(node, |ctx| {
        let main = Window::main();
        assert_eq!(main.keep_screen_awake(ctx), Some(false));
        assert_eq!(main.set_keep_screen_awake(ctx, true), Ok(()));
        // Applied state stays false until the backend applies it.
        assert_eq!(main.keep_screen_awake(ctx), Some(false));
        assert_eq!(
            ctx.resource::<WindowCommands>().unwrap().queue,
            vec![WindowCommand::SetKeepScreenAwake {
                id: WindowId::PRIMARY,
                keep_awake: true,
            }]
        );
        ctx.resource_mut::<WindowCommands>().unwrap().queue.clear();

        // Without acacia-rendering resolver, non-nil fails with RenderingUnavailable,
        // render textures fail with UnsupportedWindowIcon, and nil succeeds.
        assert!(matches!(
            main.set_icon(ctx, texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(1))),
            Err(WindowError::UnsupportedWindowIcon(_))
        ));
        assert_eq!(
            main.set_icon(
                ctx,
                texture_ref_from_parts(TextureRefParts::Texture(AssetId::from_stable_name("window-icon")))
            ),
            Err(WindowError::RenderingUnavailable)
        );
        assert_eq!(main.set_icon(ctx, TextureRef::nil()), Ok(()));
        assert_eq!(
            ctx.resource::<WindowCommands>().unwrap().queue,
            vec![WindowCommand::SetIcon {
                id: WindowId::PRIMARY,
                icon: None,
            }]
        );
    });

    let (mut harness, node) = harness_with_dialogs(true, true);
    harness.ctx(node, |ctx| {
        let main = Window::main();
        let tex = texture_ref_from_parts(TextureRefParts::RuntimeTexture(5));
        assert_eq!(main.set_icon(ctx, tex), Ok(()));
        assert_eq!(ctx.resource::<WindowIcons>().unwrap().texture(WindowId::PRIMARY), tex);
        assert!(ctx.resource::<WindowIcons>().unwrap().has_pending());
    });
}
