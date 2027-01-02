use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::Vector2;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_value::Value;

#[test]
fn transition_and_animation_events_reach_engine_event_queue_respecting_listeners_and_immediate_suppression() {
    use std::sync::{Arc, Mutex};

    type HeardEvents = Arc<Mutex<Vec<(Entity, String, u32)>>>;

    struct MotionListener {
        node: Entity,
        stop: bool,
        log: HeardEvents,
    }

    impl acacia_ui_api::UIListenerCallback for MotionListener {
        fn call(
            &self,
            _world: &mut World,
            call: acacia_ui_api::UIListenerCall<'_>,
            outcome: &mut acacia_ui_api::UIDispatchOutcome,
        ) {
            self.log
                .lock()
                .unwrap()
                .push((self.node, call.event.event_type().to_owned(), call.event.subject()));
            if self.stop {
                outcome.propagation_stopped = true;
            }
        }
        fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
            acacia_ui_api::UIListenerHostKind::Engine
        }
    }

    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #box { width: 10px; height: 10px; opacity: 1; transition: opacity 1s linear 0.5s; }
        #box.dim { opacity: 0; }
        #box.faint { opacity: 0.5; }
        #box.notr { transition: none; }
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #spin, #blocked { width: 10px; height: 10px; }
        #spin.on, #blocked.on { animation: fade 1s linear 0.5s; }
        </style></head><body>
        <div id="outer">
            <div id="box"></div>
            <div id="spin"></div>
            <div id="muted">
                <div id="blocked"></div>
            </div>
        </div>
        </body></html>"#,
    );
    let box_node = h.node("#box");
    let outer_node = h.node("#outer");
    let spin_node = h.node("#spin");
    let muted_node = h.node("#muted");
    let blocked_node = h.node("#blocked");
    let heard: HeardEvents = Arc::default();
    let add = |h: &mut UIAppHarness, node: Entity, events: &[&str], stop: bool| {
        let canvas = h.canvas;
        UIDocumentStore::with_instance_mut(&mut h.app.world, canvas, |world, state| {
            for &event_type in events {
                state
                    .add_event_listener(
                        world,
                        node,
                        event_type,
                        acacia_ui_api::UIListenerOptions::default()
                            .with_capture(false)
                            .with_passive(true)
                            .with_once(false),
                        Arc::new(MotionListener {
                            node,
                            stop,
                            log: Arc::clone(&heard),
                        }),
                    )
                    .unwrap();
            }
        })
        .unwrap();
    };
    let transition_events = &["transitionstart", "transitionend", "transitioncancel"];
    let animation_events = &[
        "animationstart",
        "animationiteration",
        "animationend",
        "animationcancel",
    ];
    add(&mut h, outer_node, transition_events, false);
    add(&mut h, outer_node, animation_events, false);
    add(&mut h, box_node, transition_events, true);
    add(&mut h, muted_node, animation_events, true);

    let opacity_subj = opacity_id().value();
    let fade_subj = UIActionId::from_name("fade").value();

    // 1. Delayed transition emits Start on transitionrun (mount) and End at 1.5s;
    //    stop_propagation on #box blocks #outer from hearing #box.
    h.set_class("#box", "dim", true);
    assert_eq!(
        h.step(0.1),
        [(box_node, UIEventId::Transition, UIEventPhase::Start, opacity_subj)]
    );
    assert_eq!(
        *heard.lock().unwrap(),
        [(box_node, "transitionstart".to_owned(), opacity_subj)]
    );
    heard.lock().unwrap().clear();
    assert_eq!(h.step(0.5), []);
    assert_eq!(h.step(0.5), []);
    assert_eq!(
        h.step(0.6),
        [(box_node, UIEventId::Transition, UIEventPhase::End, opacity_subj)]
    );
    assert_eq!(
        *heard.lock().unwrap(),
        [(box_node, "transitionend".to_owned(), opacity_subj)]
    );
    heard.lock().unwrap().clear();
    assert_eq!(h.step(0.5), []);

    // 2. Canceling an underway transition (removing transition mid-flight) emits Cancel and starts no new track.
    h.set_class("#box", "faint", true);
    assert_eq!(
        h.step(0.0),
        [(box_node, UIEventId::Transition, UIEventPhase::Start, opacity_subj)]
    );
    heard.lock().unwrap().clear();
    assert_eq!(h.step(0.6), []);
    h.set_class("#box", "notr", true);
    h.set_class("#box", "faint", false);
    h.set_class("#box", "dim", false);
    assert_eq!(
        h.step(0.0),
        [(box_node, UIEventId::Transition, UIEventPhase::Cancel, opacity_subj)]
    );
    heard.lock().unwrap().clear();

    // 3. Animation fires Start after its delay (bubbling to #outer);
    //    #blocked is stopped by #muted's stop_propagation and never reaches #outer.
    h.set_class("#blocked", "on", true);
    h.set_class("#spin", "on", true);
    assert_eq!(h.step(0.0), []);
    assert_eq!(h.step(0.1), []);
    let started = h.step(0.45);
    assert!(started.contains(&(spin_node, UIEventId::Animation, UIEventPhase::Start, fade_subj)));
    assert!(started.contains(&(blocked_node, UIEventId::Animation, UIEventPhase::Start, fade_subj)));
    assert_eq!(started.len(), 2, "one target record per animating element: {started:?}");
    let outer_started: Vec<_> = heard
        .lock()
        .unwrap()
        .iter()
        .filter(|entry| entry.0 == outer_node)
        .cloned()
        .collect();
    assert_eq!(
        outer_started,
        [(outer_node, "animationstart".to_owned(), fade_subj)],
        "only #spin reaches #outer; #muted stops #blocked"
    );
    heard.lock().unwrap().clear();
    let ended = h.step(1.0);
    assert!(ended.contains(&(spin_node, UIEventId::Animation, UIEventPhase::End, fade_subj)));
    assert!(ended.contains(&(blocked_node, UIEventId::Animation, UIEventPhase::End, fade_subj)));
    assert_eq!(ended.len(), 2);
    let outer_ended: Vec<_> = heard
        .lock()
        .unwrap()
        .iter()
        .filter(|entry| entry.0 == outer_node)
        .cloned()
        .collect();
    assert_eq!(outer_ended, [(outer_node, "animationend".to_owned(), fade_subj)]);
}

#[test]
fn screen_space_ui_keeps_animating_while_world_space_ui_freezes_at_game_scale_zero() {
    let ui_clock = ClockId::new("ui").unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(UIPlugin);
    app.add_plugin(TweenPlugin::default());

    let doc_bytes = acacia_ui_mount::test_support::compiled_bytes(
        r#"<!DOCTYPE html><html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #box { opacity: 0; animation: fade 1s linear; }
        </style></head><body><div id="box">hi</div></body></html>"#,
    );
    let screen_doc_id = AssetId::new();
    let world_doc_id = AssetId::new();
    let custom_doc_id = AssetId::new();
    let (screen_doc, world_doc, custom_doc) = {
        let server = app.world.resource::<acacia_loader::AssetServer>();
        (
            server.load_from_bytes::<NodeAsset>(screen_doc_id, &doc_bytes),
            server.load_from_bytes::<NodeAsset>(world_doc_id, &doc_bytes),
            server.load_from_bytes::<NodeAsset>(custom_doc_id, &doc_bytes),
        )
    };

    let make_canvas = |doc: Handle<NodeAsset>, mode, placement: Option<acacia_core::Entity>, clock| {
        UICanvas::default()
            .with_document_id_handle(doc)
            .with_mode(mode)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_world_placement(placement.map(acacia_ui_mount::engine::world_placement_from_entity_unchecked))
            .with_reference_resolution(Vector2::new(800.0, 600.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(4.0, 3.0))
            .with_depth_test(true)
            .with_face_camera(false)
            .with_clock(clock)
    };

    let screen_e = app.world.spawn();
    app.world.add_component(
        screen_e,
        make_canvas(screen_doc, RenderMode::ScreenSpaceOverlay, None, None),
    );

    let placement = app.world.spawn();
    let world_e = app.world.spawn();
    app.world.add_component(
        world_e,
        make_canvas(world_doc, RenderMode::WorldSpace, Some(placement), None),
    );

    let custom_e = app.world.spawn();
    app.world.add_component(
        custom_e,
        make_canvas(custom_doc, RenderMode::ScreenSpaceOverlay, None, Some(ui_clock)),
    );

    {
        let mut time = app.world.resource_mut::<Time>();
        time.add_clock(ui_clock).unwrap();
        time.set_clock_scale(ui_clock, 2.0).unwrap();
        time.set_time_scale(0.0).unwrap();
    }

    app.update();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.25);
    app.update();

    let opacity_of = |entity| {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let node = state.element_handle(&app.world, "box").unwrap();
        state
            .style(&app.world, state.resolve(&app.world, node).unwrap())
            .opacity
    };
    assert_close(opacity_of(world_e), 0.0);
    assert_close(opacity_of(screen_e), 0.25);
    assert_close(opacity_of(custom_e), 0.5);
}

#[test]
fn on_demand_frame_demand_tracks_running_ui_tracks_and_stops_when_settled() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #anim { opacity: 1; animation: fade 1s linear 0.5s; }
        </style></head><body><div id="anim"></div></body></html>"#,
    );
    let ask = |h: &mut UIAppHarness, dt: f32| {
        let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
        demand.take_work();
        h.world_mut().insert_resource(demand.clone());
        h.step(dt);
        demand.take_work().update
    };
    assert!(ask(&mut h, 0.25), "waiting out delay still asks");
    assert!(ask(&mut h, 0.75), "running asks");
    assert!(!ask(&mut h, 1.0), "finished stops asking");
}

#[test]
fn post_input_checked_transition_paints_start_value_before_advancing() {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..Default::default()
    });
    app.add_plugin(acacia_input::InputPlugin);
    app.add_plugin(UIPlugin);
    app.add_plugin(TweenPlugin::default());

    let doc = acacia_ui_mount::test_support::compile(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
        #t { width: 20px; height: 20px; background-color: transparent; transition: background-color 1s linear; }
        #t:checked { background-color: red; }
        </style></head><body><input id="t" type="checkbox"></body></html>"#,
    );
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(Handle::new(AssetId::new()))
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(200.0, 200.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(2.0, 2.0))
            .with_depth_test(false)
            .with_face_camera(false),
    );
    let state = acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_shared(
        &mut app.world,
        canvas,
        Arc::new(doc),
        None,
        acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [2.0, 2.0],
            depth_test: false,
            face_camera: false,
            clock: ClockId::REAL,
        },
    );
    app.world.resource_mut::<UIDocumentStore>().insert(canvas, state);
    app.update();

    let send_pointer = |app: &mut App, pressed: bool| {
        let buttons: &[&str] = if pressed { &["LeftButton"] } else { &[] };
        acacia_ui_input::test_support::drive_window_pointer(&mut app.world, [10.0, 10.0], buttons);
        app.update();
    };

    send_pointer(&mut app, true);
    send_pointer(&mut app, false);

    let bg = {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.query_selector(&app.world, "#t").unwrap();
        assert!(state.is_checked(&app.world, node));
        state.style(&app.world, node).background_color
    };
    assert!(
        bg.a() < 0.01,
        "checked interaction frame must paint start color, got {bg:?}"
    );

    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_before_schedule(Duration::from_millis(500));
    app.update();

    let halfway = {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.query_selector(&app.world, "#t").unwrap();
        state.style(&app.world, node).background_color
    };
    assert!(
        (halfway.r() - 0.5).abs() < 0.02 && (halfway.a() - 0.5).abs() < 0.02,
        "got {halfway:?}"
    );
}

#[test]
fn delay_interruption_emits_transition_cancel_and_animation_iteration_emits_update() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #tr { opacity: 1; transition: opacity 1s linear 0.5s; }
        #tr.dim { opacity: 0; }
        @keyframes pulse { from { opacity: 0; } to { opacity: 1; } }
        #multi, #frac, #single, #neg { opacity: 1; }
        #multi.on { animation: pulse 1s linear 3; }
        #frac.on { animation: pulse 1s linear 2.5; }
        #single.on { animation: pulse 1s linear 1; }
        #neg.on { animation: pulse 1s linear -1.5s 3; }
        </style></head><body>
        <div id="tr"></div>
        <div id="multi"></div>
        <div id="frac"></div>
        <div id="single"></div>
        <div id="neg"></div>
        </body></html>"#,
    );

    struct NoopListener;
    impl acacia_ui_api::UIListenerCallback for NoopListener {
        fn call(
            &self,
            _world: &mut World,
            _call: acacia_ui_api::UIListenerCall<'_>,
            _outcome: &mut acacia_ui_api::UIDispatchOutcome,
        ) {
        }
        fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
            acacia_ui_api::UIListenerHostKind::Engine
        }
    }

    let tr_node = h.node("#tr");
    let multi_node = h.node("#multi");
    let frac_node = h.node("#frac");
    let single_node = h.node("#single");
    let neg_node = h.node("#neg");
    UIDocumentStore::with_instance_mut(&mut h.app.world, h.canvas, |world, state| {
        let options = acacia_ui_api::UIListenerOptions::default()
            .with_capture(false)
            .with_passive(true)
            .with_once(false);
        for event_type in ["transitionstart", "transitionend", "transitioncancel"] {
            state
                .add_event_listener(world, tr_node, event_type, options, Arc::new(NoopListener))
                .unwrap();
        }
        for node in [multi_node, frac_node, single_node, neg_node] {
            for event_type in [
                "animationstart",
                "animationiteration",
                "animationend",
                "animationcancel",
            ] {
                state
                    .add_event_listener(world, node, event_type, options, Arc::new(NoopListener))
                    .unwrap();
            }
        }
    })
    .unwrap();
    let op_subj = opacity_id().value();
    let pulse_subj = UIActionId::from_name("pulse").value();

    // Delayed transition fires Start on mount (transitionrun) and Cancel when interrupted before delay expires.
    h.set_class("#tr", "dim", true);
    assert_eq!(
        h.step(0.0),
        [(tr_node, UIEventId::Transition, UIEventPhase::Start, op_subj)]
    );
    assert_eq!(h.step(0.2), []);
    h.set_class("#tr", "dim", false);
    assert_eq!(
        h.step(0.0),
        [
            (tr_node, UIEventId::Transition, UIEventPhase::Cancel, op_subj),
            (tr_node, UIEventId::Transition, UIEventPhase::Start, op_subj),
        ]
    );
    h.set_class("#tr", "dim", true);
    assert_eq!(
        h.step(0.0),
        [
            (tr_node, UIEventId::Transition, UIEventPhase::Cancel, op_subj),
            (tr_node, UIEventId::Transition, UIEventPhase::Start, op_subj),
        ]
    );

    // Multi-iteration and fractional-iteration animations emit Update per iteration boundary (not on End).
    h.set_class("#multi", "on", true);
    h.set_class("#frac", "on", true);
    h.set_class("#single", "on", true);
    h.set_class("#neg", "on", true);
    let t0 = h.step(0.0);
    assert!(t0.contains(&(multi_node, UIEventId::Animation, UIEventPhase::Start, pulse_subj)));
    assert!(t0.contains(&(frac_node, UIEventId::Animation, UIEventPhase::Start, pulse_subj)));
    assert!(t0.contains(&(single_node, UIEventId::Animation, UIEventPhase::Start, pulse_subj)));
    assert!(t0.contains(&(neg_node, UIEventId::Animation, UIEventPhase::Start, pulse_subj)));
    assert!(!t0.iter().any(|ev| ev.2 == UIEventPhase::Update));

    // At t = 1.0: multi & frac complete iteration 0 -> Update; single completes -> End (no Update);
    // neg started at 1.5 so at t = 1.0 local = 2.5 -> iteration 2 Update!
    let t1 = h.step(1.0);
    assert!(t1.contains(&(multi_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));
    assert!(t1.contains(&(frac_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));
    assert!(t1.contains(&(single_node, UIEventId::Animation, UIEventPhase::End, pulse_subj)));
    assert!(!t1.contains(&(single_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));
    assert!(t1.contains(&(neg_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));

    // At t = 1.5: neg reaches 3.0 -> End (no extra Update).
    let t15 = h.step(0.5);
    assert!(t15.contains(&(neg_node, UIEventId::Animation, UIEventPhase::End, pulse_subj)));
    assert!(!t15.contains(&(neg_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));

    // At t = 2.0: multi & frac hit iteration 2 -> Update.
    let t2 = h.step(0.5);
    assert!(t2.contains(&(multi_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));
    assert!(t2.contains(&(frac_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));

    // At t = 2.5: frac ends cleanly with NO Update coinciding with End.
    let t25 = h.step(0.5);
    assert!(t25.contains(&(frac_node, UIEventId::Animation, UIEventPhase::End, pulse_subj)));
    assert!(!t25.contains(&(frac_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));

    // At t = 3.0: multi ends cleanly with NO Update coinciding with End.
    let t3 = h.step(0.5);
    assert!(t3.contains(&(multi_node, UIEventId::Animation, UIEventPhase::End, pulse_subj)));
    assert!(!t3.contains(&(multi_node, UIEventId::Animation, UIEventPhase::Update, pulse_subj)));
}

#[test]
fn css_material_transitions_and_keyframes_restore() {
    let mut h = UIAppHarness::new(
        r#"<!DOCTYPE html><html><head><style>
        #box { width: 10px; height: 10px; -acacia-material-mix: 1; transition: -acacia-material-mix 1s linear; }
        #box.off { -acacia-material-mix: 0; }
        @keyframes pulse_mix { 0% { -acacia-material-mix: 0.2; } 100% { -acacia-material-mix: 0.8; } }
        #absent { width: 10px; height: 10px; animation: pulse_mix 1s linear; }
        </style></head><body><div id="box"></div><div id="absent"></div></body></html>"#,
    );

    let read_mix = |h: &UIAppHarness, selector: &str| {
        let node = h.node(selector);
        h.world()
            .resource::<UIDocumentStore>()
            .get(h.canvas)
            .unwrap()
            .style(h.world(), node)
            .material_properties
            .get("mix")
            .cloned()
    };

    // Frame 0 `@keyframes` samples 0% (`0.2`) onto `#absent`, which had no base `material-mix`.
    assert_eq!(read_mix(&h, "#absent"), Some(Value::from_f32(0.2)));

    // Transition on `material-mix` samples at 0.5s cleanly.
    h.set_class("#box", "off", true);
    h.step(0.0);
    h.step(0.5);
    let Some(Value::Float(mid)) = read_mix(&h, "#box") else {
        panic!("expected animated material-mix");
    };
    assert!((mid - 0.5).abs() < 1e-4, "expected 0.5, got {mid}");

    // At t = 1.0s both `#box` transition ends (`0.0`) and `fill: none` `@keyframes` on `#absent` clears back to absent.
    h.step(0.5);
    assert_eq!(read_mix(&h, "#box"), Some(Value::Float(0.0)));
    assert_eq!(read_mix(&h, "#absent"), None);
}
