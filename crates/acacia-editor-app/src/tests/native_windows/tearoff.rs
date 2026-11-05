use super::*;
use acacia_app::FrameExecution;
use std::time::Instant;

#[test]
#[ignore = "phase timing; run only after the shared quiet flag"]
fn measure_secondary_canvas_phases() {
    let (mut app, thread, _) = driver::service_fixture();
    acacia_ecs::schedule::enable_profiling(true);
    for trial in 0..2 {
        let started = Instant::now();
        let (window, canvas) = super::super::create_canvas_window(&mut app.world, "Log").unwrap();
        eprintln!(
            "phase trial={trial} create_canvas_us={}",
            started.elapsed().as_micros()
        );
        app.world.resource_mut::<WindowCommands>().queue.clear();
        let mut frame = app.world.resource::<EditorDock>().frames[&0].clone();
        frame.owner = acacia_editor::dock::controller::DockWindow::Floating("log".into());
        frame
            .leaves
            .retain(|leaf| leaf.selected_panel == "inspector");
        let leaf = &mut frame.leaves[0];
        (leaf.x, leaf.y, leaf.w, leaf.h) = (0.0, 0.0, 520.0, 620.0);
        leaf.selected_panel = "log".into();
        leaf.tabs = vec![acacia_editor::dock::controller::DockTab {
            panel_id: "log".into(),
            title: "Log".into(),
            short_title: "Log".into(),
            active: true,
        }];
        frame.splitters.clear();
        app.world
            .resource_mut::<EditorDock>()
            .frames
            .insert(window.0, frame);
        let scripts = Instant::now();
        acacia_runtime::NativeScriptHost::attach_authored(&mut app).unwrap();
        eprintln!(
            "phase trial={trial} attach_scripts_us={}",
            scripts.elapsed().as_micros()
        );
        let mut first_layout = None;
        let mut first_paint = None;
        let mut first_content = None;
        let mut first_presentable = None;
        let mut eligible_paint_frames = 0;
        let mut eligible_background_frames = 0;
        let mut main_paint_frames = 0;
        for tick in 1..=5 {
            let update = Instant::now();
            app.run_frame(FrameExecution::UpdateOnly);
            let update_us = update.elapsed().as_micros();
            let presentable = app
                .world
                .resource::<acacia_window::WindowPreparation>()
                .is_ready(&app.world, window);
            print_schedule(trial, tick, "update");
            let paint = Instant::now();
            app.run_frame(FrameExecution::RenderOnly);
            let paint_us = paint.elapsed().as_micros();
            print_schedule(trial, tick, "paint");
            app.world.resource_mut::<WindowCommands>().queue.clear();
            let store = app.world.resource::<acacia_ui::UiDocumentStore>();
            let chrome = store.get(canvas).is_some_and(|document| {
                document
                    .element_handle("dock-redock")
                    .is_some_and(|element| document.semantics().get(element).is_some())
            });
            let layout = store
                .get(canvas)
                .and_then(|document| document.layout_rect(document.root()));
            let entries = &app
                .world
                .resource::<acacia_ui_paint::UiOverlayDrawList>()
                .entries;
            let main_batches: usize = entries
                .iter()
                .filter(|entry| entry.target_window == acacia_window::PRIMARY_WINDOW_ID)
                .map(|entry| entry.batch_count)
                .sum();
            let secondary_batches: usize = entries
                .iter()
                .filter(|entry| entry.target_window == window)
                .map(|entry| entry.batch_count)
                .sum();
            if layout
                .as_ref()
                .is_some_and(|rect| rect.width > 0.0 && rect.height > 0.0)
            {
                first_layout.get_or_insert((tick, started.elapsed().as_micros()));
            }
            if secondary_batches > 0 {
                first_paint.get_or_insert((tick, started.elapsed().as_micros()));
            }
            if chrome {
                first_content.get_or_insert((tick, started.elapsed().as_micros()));
            }
            if presentable {
                first_presentable.get_or_insert((tick, started.elapsed().as_micros()));
                eligible_paint_frames += 1;
                eligible_background_frames += usize::from(secondary_batches <= 1);
            }
            main_paint_frames += usize::from(main_batches > 0);
            let bounds = app
                .world
                .resource::<EditorDock>()
                .bounds
                .get(&window.0)
                .copied();
            eprintln!(
                "phase trial={trial} tick={tick} update_us={update_us} paint_us={paint_us} chrome={chrome} presentable={presentable} layout={layout:?} main_batches={main_batches} secondary_batches={secondary_batches} bounds={bounds:?}"
            );
        }
        eprintln!(
            "summary trial={trial} first_layout={first_layout:?} first_paint={first_paint:?} first_content={first_content:?} first_presentable={first_presentable:?} eligible_paint_frames={eligible_paint_frames} eligible_background_frames={eligible_background_frames} main_paint_frames={main_paint_frames}"
        );
        app.world.despawn(canvas);
        app.world.resource_mut::<Windows>().remove(window);
    }
    acacia_ecs::schedule::enable_profiling(false);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn secondary_first_present_has_content_fitted_to_its_window() {
    for (panel, title) in [("log", "Log"), ("inspector", "Inspector")] {
        for scale in [1.0, 2.0] {
            let (mut app, thread, _) = driver::service_fixture();
            let (window, canvas) =
                super::super::create_canvas_window(&mut app.world, title).unwrap();
            let native = app.world.resource_mut::<Windows>().get_mut(window).unwrap();
            native.scale_factor = scale;
            native.width = (520.0 * scale) as u32;
            native.height = (620.0 * scale) as u32;
            app.world.resource_mut::<WindowCommands>().queue.clear();
            let mut frame = app.world.resource::<EditorDock>().frames[&0].clone();
            frame.owner = acacia_editor::dock::controller::DockWindow::Floating(panel.into());
            frame
                .leaves
                .retain(|leaf| leaf.selected_panel == "inspector");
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
                .insert(window.0, frame);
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
                let entries = &app
                    .world
                    .resource::<acacia_ui_paint::UiOverlayDrawList>()
                    .entries;
                main_frames += usize::from(entries.iter().any(|entry| {
                    entry.target_window == acacia_window::PRIMARY_WINDOW_ID && entry.batch_count > 1
                }));
                if !eligible {
                    continue;
                }
                assert!(
                    entries
                        .iter()
                        .any(|entry| entry.target_window == window && entry.batch_count > 1),
                    "{title} at scale {scale}: first present contained only the background"
                );
                let store = app.world.resource::<acacia_ui::UiDocumentStore>();
                let document = store.get(canvas).unwrap();
                let chrome = document.element_handle("dock-redock").unwrap();
                assert!(document.semantics().get(chrome).is_some());
                let rect = |name: &str| {
                    document
                        .layout_rect(
                            document
                                .resolve(document.element_handle(name).unwrap())
                                .unwrap(),
                        )
                        .unwrap()
                };
                let area = rect("dock-area");
                let content = rect(&format!("{panel}-panel"));
                assert!((content.x + content.width - area.x - area.width).abs() < 0.5);
                assert!((content.y + content.height - area.y - area.height).abs() < 0.5);
                first_present = Some(tick);
                break;
            }
            eprintln!(
                "first present: panel={panel} scale={scale} tick={first_present:?} main_frames={main_frames}"
            );
            assert!(first_present.is_some(), "{title} never became presentable");
            assert_eq!(main_frames, first_present.unwrap());
            app.shutdown().unwrap();
            thread.stop().unwrap();
        }
    }
}

fn print_schedule(trial: usize, tick: usize, half: &str) {
    if let Some(timing) = acacia_ecs::schedule::take_frame_timings() {
        for (index, entry) in timing.system_timings.iter().enumerate() {
            eprintln!(
                "system trial={trial} tick={tick} half={half} index={index} phase={} name={} us={:.3}",
                entry.phase, entry.name, entry.duration_us
            );
        }
    }
}
