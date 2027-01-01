use super::activity::{rows, show, source};
use super::*;
use acacia_editor_host::{
    profiler_metrics_projection::{CounterRow, GaugeRow},
    render_coordinator::tick::ProfilerPanelUpdate,
};
use acacia_editor_ui::{
    platform::{EditorPlatform, PlatformRequest},
    profiler::EditorProfiler,
};
use acacia_profiler::{
    GpuPassTiming, PhaseTimings, ProfilerConfig, ProfilerDetailLevel, ProfilerFrame, ProfilerFrameSummary,
    ProfilerSnapshot, ProfilerTarget, SpanRecord, SystemTiming,
};

#[test]
fn captured_frames_update_without_session_changes_and_keep_selection_identity() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    let frame = u64::MAX - 1;
    let version = thread.handle().version();
    app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: vec![ProfilerFrameSummary {
                frame_number: frame,
                total_us: 20_000.0,
            }],
            selected_frame: Some(ProfilerFrame {
                frame_number: frame,
                total_us: 20_000.0,
                dropped_spans: 0,
                phases: PhaseTimings::default(),
                systems: vec![SystemTiming {
                    name: "render".into(),
                    phase: "Render".into(),
                    start_us: 0.0,
                    duration_us: 1_000.0,
                    thread_index: 0,
                    exclusive: false,
                }],
                spans: vec![SpanRecord {
                    name: "nested work".into(),
                    depth: 2,
                    start_us: 0.0,
                    duration_us: 10.0,
                    thread_id: 0,
                }],
                counters: vec![],
                gauges: vec![],
                gpu_passes: vec![],
            }),
        },
        ..ProfilerPanelUpdate::default()
    });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(thread.handle().version(), version);
    assert_eq!(rows(&app, canvas, "profiler-frames").len(), 1);
    assert_eq!(rows(&app, canvas, "profiler-systems").len(), 1);
    assert_eq!(rows(&app, canvas, "profiler-spans").len(), 1);
    let click = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        let status = document.element_handle(&app.world, "profiler-status").unwrap();
        assert!(
            acacia_ui_mount::presentation_text(&app.world, document, status)
                .unwrap()
                .contains(&frame.to_string())
        );
        let chart = document.element_handle(&app.world, "profiler-frames").unwrap();
        let key = acacia_ui_mount::UISelectionKey::Text(frame.to_string());
        let bar = document
            .collection_item_handle(&app.world, chart, &key, "profiler-bar")
            .unwrap();
        assert_eq!(
            acacia_ui_mount::presentation_element_rect(&app.world, document, bar)
                .unwrap()
                .height
                .get(),
            50.0
        );
        let button = document
            .collection_item_handle(&app.world, chart, &key, "profiler-frame")
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, button).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, click);
    let selected = thread.handle().read().snapshot.presentation.profiler.clone();
    assert_eq!(selected.selected, Some(frame));
    assert!(!selected.follow_live);
    let export = source(&app, canvas, "profiler-export");
    finish_field(
        &mut app,
        canvas,
        export,
        acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
    );
    assert!(matches!(
        app.world.resource::<EditorPlatform>().requests.as_slice(),
        [PlatformRequest::ExportTrace]
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A profiler update that came without any session change redraws the
/// profiler panel and leaves the rest of the shell as it was published.
#[test]
fn a_profiler_update_republishes_only_the_profiler_panel() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    let menus = |app: &App| {
        app.world
            .resource::<acacia_window::WindowMenus>()
            .get(PRIMARY_WINDOW_ID)
            .len()
    };
    assert!(menus(&app) > 0, "the shell publishes the menu bar");
    // Only a publish of the whole shell puts the menus back.
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set(PRIMARY_WINDOW_ID, Vec::new());

    app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: (0..3)
                .map(|frame_number| ProfilerFrameSummary {
                    frame_number,
                    total_us: 1_000.0,
                })
                .collect(),
            selected_frame: None,
        },
        ..ProfilerPanelUpdate::default()
    });
    run_until_idle(&mut app);

    assert_eq!(rows(&app, canvas, "profiler-frames").len(), 3);
    assert_eq!(menus(&app), 0, "the menus were published again for a profiler update");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn item_rect(
    app: &App,
    canvas: acacia_core::Entity,
    view: &str,
    key: &str,
    local: &str,
) -> acacia_ui_api::UIElementRect {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let element = document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, view).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap()
}

/// Frames that stream in on every update keep the bars already drawn at
/// their heights, as Slint's sparkline does while the editor runs, and each
/// phase's bar fills its share of the phase column.
#[test]
fn streamed_frames_keep_their_bars_and_phases_fill_their_share() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    // Any four frames in a row hold one of each length, so the tallest is
    // always 4 ms and a frame's bar keeps its height while it is shown.
    let summary = |frame: u64| ProfilerFrameSummary {
        frame_number: frame,
        total_us: 1_000.0 * (frame % 4 + 1) as f64,
    };
    let update = |summaries: Vec<ProfilerFrameSummary>, detail: Option<ProfilerFrame>| ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries,
            selected_frame: detail,
        },
        ..ProfilerPanelUpdate::default()
    };
    for end in 4..=13 {
        app.world
            .resource_mut::<EditorProfiler>()
            .receive(update((end - 4..end).map(summary).collect(), None));
        app.update();
    }
    // Frames 9 and 11 take 2 and 4 ms, so their bars land on whole pixels,
    // and both were drawn before the newest frame streamed in.
    for frame in [9u64, 11] {
        assert_eq!(
            item_rect(&app, canvas, "profiler-frames", &frame.to_string(), "profiler-bar")
                .height
                .get(),
            50.0 * (frame % 4 + 1) as f32 / 4.0,
            "frame {frame}"
        );
    }
    let phases = PhaseTimings {
        early_update: std::time::Duration::from_millis(4),
        fixed_update: std::time::Duration::from_millis(2),
        ..PhaseTimings::default()
    };
    app.world.resource_mut::<EditorProfiler>().receive(update(
        (8..12).map(summary).collect(),
        Some(ProfilerFrame {
            frame_number: 11,
            total_us: 6_000.0,
            dropped_spans: 0,
            phases,
            systems: vec![],
            spans: vec![],
            counters: vec![],
            gauges: vec![],
            gpu_passes: vec![],
        }),
    ));
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    for (phase, share) in [("EarlyUpdate", 1.0), ("FixedUpdate", 0.5), ("Update", 0.0)] {
        let track = item_rect(&app, canvas, "profiler-phases", phase, "profiler-phase-track");
        let fill = item_rect(&app, canvas, "profiler-phases", phase, "profiler-phase-fill");
        assert_eq!(fill.width.get(), track.width.get() * share, "{phase}");
        assert_eq!(fill.height.get(), 10.0, "{phase}");
        assert_eq!(fill.y - track.y, (track.height.get() - 10.0) / 2.0, "{phase}");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Frames that reach the editor several at a time, as they do when the
/// project runs faster than the editor draws, stand at their heights on the
/// update they arrive, the newest among them, as Slint binds each bar's
/// height to its row.
#[test]
fn frames_stand_at_their_heights_on_the_update_they_arrive() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    let summary = |frame: u64| ProfilerFrameSummary {
        frame_number: frame,
        total_us: 1_000.0 * (frame % 5 + 1) as f64,
    };
    for end in [8u64, 16, 24] {
        app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
            enabled: true,
            follow_live: true,
            snapshot: ProfilerSnapshot {
                target: ProfilerTarget::EditorViewport,
                summaries: (0..end).map(summary).collect(),
                selected_frame: None,
            },
            ..ProfilerPanelUpdate::default()
        });
        app.update();
        for frame in 0..end {
            assert_eq!(
                item_rect(&app, canvas, "profiler-frames", &frame.to_string(), "profiler-bar")
                    .height
                    .get(),
                10.0 * (frame % 5 + 1) as f32,
                "frame {frame} of {end}"
            );
        }
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Neighbouring bars meet edge to edge, as in Slint's sparkline, where the
/// dock solves the panel to a fraction of a pixel.
#[test]
fn bars_meet_edge_to_edge_at_a_fractional_dock_position() {
    let (mut app, thread, canvas) = service_fixture();
    {
        let mut dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
        let leaf = dock
            .frames
            .get_mut(&0)
            .unwrap()
            .leaves
            .iter_mut()
            .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == "profiler"))
            .unwrap();
        leaf.x = leaf.x.round() + 0.4;
        leaf.w = leaf.w.round() - 0.4;
    }
    show(&mut app, "profiler");
    app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: (0..240)
                .map(|frame| ProfilerFrameSummary {
                    frame_number: frame,
                    total_us: 10_000.0,
                })
                .collect(),
            selected_frame: None,
        },
        ..ProfilerPanelUpdate::default()
    });
    run_until_idle(&mut app);
    let bars: Vec<_> = (0..240u64)
        .map(|frame| item_rect(&app, canvas, "profiler-frames", &frame.to_string(), "profiler-bar"))
        .collect();
    // Layout keeps the bars' fractions; paint draws each bar's end on the
    // pixel edge it draws the next bar's start on.
    for (frame, pair) in bars.windows(2).enumerate() {
        assert_eq!(
            painted_edge(&app, pair[0].x + pair[0].width.get()),
            painted_edge(&app, pair[1].x),
            "the bar of frame {frame} ends apart from the next on the window's pixels"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Systems, Spans and GPU start from their least widths and share what the
/// phases leave three to one to one, as Slint's stretch lays them out, so
/// Spans and GPU begin where Slint draws them. GPU's least width is its
/// caption's while it says no timing was captured, as in Slint, whose
/// elided caption still asks for its whole text.
#[test]
fn detail_columns_grow_from_their_least_widths() {
    let (mut app, thread, canvas) = service_fixture();
    // The columns' cards and gaps take 650 px before any column grows, more
    // than the bottom panel of a 1280 px window holds, so the panel is
    // dragged wide enough to leave the columns room to share.
    widen(&mut app, "profiler", 900.0);
    show(&mut app, "profiler");
    run_until_idle(&mut app);
    shares_from(&app, canvas, 132.0);
    app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: vec![ProfilerFrameSummary {
                frame_number: 3,
                total_us: 1_000.0,
            }],
            selected_frame: Some(ProfilerFrame {
                frame_number: 3,
                total_us: 1_000.0,
                dropped_spans: 0,
                phases: PhaseTimings::default(),
                systems: vec![],
                spans: vec![],
                counters: vec![],
                gauges: vec![],
                gpu_passes: vec![GpuPassTiming {
                    name: "main".into(),
                    duration_us: 100.0,
                }],
            }),
        },
        ..ProfilerPanelUpdate::default()
    });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    shares_from(&app, canvas, 120.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A duration wider than its 56 px box shows whole and reaches left from the
/// box's right edge, as Slint's right-aligned Text does for frames of ten
/// milliseconds and more.
#[test]
fn a_long_duration_shows_whole_from_its_right_edge() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    let system = |name: &str, duration_us: f64| SystemTiming {
        name: name.into(),
        phase: "Render".into(),
        start_us: 0.0,
        duration_us,
        thread_index: 0,
        exclusive: false,
    };
    app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: vec![ProfilerFrameSummary {
                frame_number: 5,
                total_us: 40_000.0,
            }],
            selected_frame: Some(ProfilerFrame {
                frame_number: 5,
                total_us: 40_000.0,
                dropped_spans: 0,
                phases: PhaseTimings::default(),
                systems: vec![system("render", 35_510.0), system("cull", 1_000.0)],
                spans: vec![],
                counters: vec![],
                gauges: vec![],
                gpu_passes: vec![],
            }),
        },
        ..ProfilerPanelUpdate::default()
    });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let [long, short] = ["0", "1"].map(|key| item_rect(&app, canvas, "profiler-systems", key, "profiler-duration"));
    assert!(long.width.get() > 56.0, "35.510 ms is {} px wide", long.width.get());
    assert_eq!(long.x + long.width.get(), short.x + short.width.get());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn toolbar_controls_switch_target_gpu_detail_and_publish_metrics() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    run_until_idle(&mut app);

    let play_btn = source(&app, canvas, "profiler-target-play");
    finish_field(
        &mut app,
        canvas,
        play_btn,
        acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
    );
    assert_eq!(
        thread.handle().read().snapshot.presentation.profiler.target,
        ProfilerTarget::PlayMode
    );
    assert!(thread.handle().read().snapshot.presentation.profiler.target_pinned);

    let detail_btn = source(&app, canvas, "profiler-detail-detailed");
    finish_field(
        &mut app,
        canvas,
        detail_btn,
        acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
    );
    assert_eq!(
        thread.handle().read().snapshot.presentation.profiler.detail_level,
        ProfilerDetailLevel::Detailed
    );

    let gpu_toggle = source(&app, canvas, "profiler-gpu-toggle");
    {
        let store = app.world.resources().borrow::<UIDocumentStore>().unwrap();
        let document = store.get(canvas).unwrap();
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        queue.begin_frame();
        let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(stream.push_mounted(
            &app.world,
            document,
            canvas,
            gpu_toggle,
            acacia_core::WindowId::PRIMARY,
            acacia_ui_api::UIEventKey::change(acacia_ui_api::UIPropertyId::VALUE),
            acacia_ui_api::UIActionModifiers::NONE,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(
                acacia_ui_api::UIValue::Boolean(true),
            )),
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(&mut app);
    assert!(thread.handle().read().snapshot.presentation.profiler.gpu_profiling);

    app.world.resource_mut::<EditorProfiler>().receive(ProfilerPanelUpdate {
        enabled: true,
        follow_live: true,
        target: ProfilerTarget::PlayMode,
        config: ProfilerConfig {
            enabled: true,
            detail_level: ProfilerDetailLevel::Detailed,
            gpu_profiling: true,
            ring_buffer_capacity: 600,
        },
        counters: vec![CounterRow {
            name: "drawCalls".into(),
            value_text: "42".into(),
        }],
        gauges: vec![GaugeRow {
            name: "fps".into(),
            value: 60.0,
            value_text: "60".into(),
        }],
        ..ProfilerPanelUpdate::default()
    });
    run_until_idle(&mut app);
    run_until_idle(&mut app);

    assert_eq!(rows(&app, canvas, "profiler-counters").len(), 1);
    assert_eq!(rows(&app, canvas, "profiler-gauges").len(), 1);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Make the dock leaf that holds `panel` `width` logical pixels wide, as a
/// reader dragging its splitter does.
/// The toolbar toggles are labels around their checkbox, so a press on the
/// icon drawn over the checkbox lands inside the label that forwards it, and
/// the follow and GPU toggles change their state from that press.
#[test]
fn a_press_on_a_toolbar_toggle_icon_changes_its_checkbox() {
    let (mut app, thread, canvas) = service_fixture();
    show(&mut app, "profiler");
    run_until_idle(&mut app);
    let profiler = |thread: &SessionThread| thread.handle().read().snapshot.presentation.profiler.clone();
    for id in ["profiler-enabled", "profiler-live", "profiler-gpu-toggle"] {
        let icon = {
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(canvas).unwrap();
            let toggle = document.element_handle(&app.world, id).unwrap();
            let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, toggle).unwrap();
            let icon = [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0];
            let checkbox = document.resolve(&app.world, toggle).unwrap();
            let hit = acacia_ui_mount::presentation_hit_test_window(&app.world, &store, document.target_window, icon)
                .unwrap();
            let hit_entity = (hit.element != 0)
                .then(|| acacia_events::u64_to_entity(hit.element))
                .unwrap();
            let mut node = document.resolve(&app.world, hit_entity).unwrap();
            let views = acacia_ui_mount::UIWorldViews::new(&app.world);
            let view = views.tree(document);
            let label = view.parent(checkbox).unwrap();
            assert_eq!(view.tag(label), "label", "{id}");
            while node != checkbox && node != label {
                node = view
                    .parent(node)
                    .unwrap_or_else(|| panic!("{id}: the press leaves its toggle"));
            }
            icon
        };
        let before = profiler(&thread);
        click_at(&mut app, icon);
        let after = profiler(&thread);
        match id {
            "profiler-live" => assert_ne!(before.follow_live, after.follow_live, "{id}"),
            "profiler-gpu-toggle" => assert_ne!(before.gpu_profiling, after.gpu_profiling, "{id}"),
            _ => {}
        }
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn widen(app: &mut App, panel: &str, width: f32) {
    let mut dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
    let leaf = dock
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel))
        .unwrap();
    leaf.w = width;
}

fn shares_from(app: &App, canvas: acacia_core::Entity, gpu_least: f32) {
    let [phases, systems, spans, gpu] = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        ["profiler-phases", "profiler-systems", "profiler-spans", "profiler-gpu"].map(|id| {
            let element = document.element_handle(&app.world, id).unwrap();
            acacia_ui_mount::presentation_element_rect(&app.world, document, element)
                .unwrap()
                .width
                .get()
        })
    };
    // Each column is a card padded 6px on either side, so the list it holds is
    // 12px narrower than the column: the fixed 220px Phases column holds a
    // 208px list, and each growing list starts 12px under its column's least
    // width.
    let inset = 2.0 * 6.0;
    assert_eq!(phases, 220.0 - inset);
    let spare = systems + spans + gpu - (160.0 - inset) - (120.0 - inset) - (gpu_least - inset);
    assert!(
        spare > 0.0,
        "the panel leaves room past the least widths: Systems {systems}, Spans {spans}, GPU {gpu}"
    );
    for (column, width, least, share) in [
        ("Systems", systems, 160.0, 0.6),
        ("Spans", spans, 120.0, 0.2),
        ("GPU", gpu, gpu_least, 0.2),
    ] {
        assert!(
            (width - (least - inset) - share * spare).abs() <= 1.0,
            "{column} is {width} px wide past a {gpu_least} px GPU"
        );
    }
}
