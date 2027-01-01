use super::*;
use acacia_app::FrameExecution;

#[test]
fn secondary_first_present_has_content_fitted_to_its_window() {
    for (panel, title) in [("log", "Log"), ("inspector", "Inspector")] {
        for scale in [1.0, 2.0] {
            let (mut app, thread, _) = driver::service_fixture();
            let (window, canvas) = super::super::create_canvas_window(&mut app.world, title, None, None).unwrap();
            let mut windows = app.world.resource_mut::<Windows>();
            let native = windows.get_mut(window).unwrap();
            native.scale_factor = scale;
            native.width = (520.0 * scale) as u32;
            native.height = (620.0 * scale) as u32;
            app.world.resource_mut::<WindowCommands>().queue.clear();
            let mut frame = app.world.resource::<EditorDock>().frames[&0].clone();
            frame.owner = acacia_editor::dock::controller::DockWindow::Floating(panel.into());
            frame.leaves.retain(|leaf| leaf.selected_panel == "inspector");
            let leaf = &mut frame.leaves[0];
            (leaf.x, leaf.y, leaf.w, leaf.h) = (0.0, 0.0, 520.0, 620.0);
            leaf.selected_panel = panel.into();
            leaf.tabs = vec![acacia_editor::dock::controller::DockTab {
                panel_id: panel.into(),
                title: title.into(),
                short_title: title.into(),
                active: true,
            }];
            frame.splitters.clear();
            app.world
                .resource_mut::<EditorDock>()
                .frames
                .insert(window.value(), frame);
            acacia_runtime::NativeScriptHost::attach_authored(&mut app).unwrap();
            let mut main_frames = 0;
            let mut first_present = None;
            for tick in 1..=6 {
                app.run_frame(FrameExecution::UpdateOnly);
                let eligible = app
                    .world
                    .resource::<acacia_window::WindowPreparation>()
                    .is_ready(&app.world, window);
                app.run_frame(FrameExecution::RenderOnly);
                app.world.resource_mut::<WindowCommands>().queue.clear();
                let entries = &app.world.resource::<acacia_ui_paint::UIOverlayDrawList>().entries;
                main_frames += usize::from(
                    entries
                        .iter()
                        .any(|entry| entry.target_window == acacia_window::PRIMARY_WINDOW_ID && entry.batch_count > 1),
                );
                if !eligible {
                    continue;
                }
                assert!(
                    entries
                        .iter()
                        .any(|entry| entry.target_window == window && entry.batch_count > 1),
                    "{title} at scale {scale}: first present contained only the background"
                );
                let store = app.world.resource::<acacia_ui_mount::UIDocumentStore>();
                let document = store.get(canvas).unwrap();
                let chrome = document.element_handle(&app.world, "dock-redock").unwrap();
                assert!(document.semantics().get(chrome).is_some());
                let rect = |name: &str| {
                    document
                        .layout_rect(
                            &app.world,
                            document
                                .resolve(&app.world, document.element_handle(&app.world, name).unwrap())
                                .unwrap(),
                        )
                        .unwrap()
                };
                let area = rect("dock-area");
                let content = rect(&format!("{panel}-panel"));
                assert!((content.x() + content.width() - area.x() - area.width()).abs() < 0.5);
                assert!((content.y() + content.height() - area.y() - area.height()).abs() < 0.5);
                first_present = Some(tick);
                break;
            }
            eprintln!("first present: panel={panel} scale={scale} tick={first_present:?} main_frames={main_frames}");
            assert!(first_present.is_some(), "{title} never became presentable");
            assert_eq!(main_frames, first_present.unwrap());
            app.shutdown().unwrap();
            thread.stop().unwrap();
        }
    }
}
