use super::*;
use acacia_tween::TweenTarget;
use acacia_ui_api::motion::{UiAnimTarget, UiMotionPort, UiPropertyPort};
use acacia_value::Value;
use glam::{Vec2, Vec4};

#[test]
fn transition_and_animation_events_reach_engine_event_queue_respecting_listeners_and_immediate_suppression() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        #box { width: 10px; height: 10px; opacity: 1; transition: opacity 1s linear 0.5s; }
        #box.dim { opacity: 0; }
        #box.faint { opacity: 0.5; }
        #box.notr { transition: none; }
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #spin, #blocked { width: 10px; height: 10px; }
        #spin.on, #blocked.on { animation: fade 1s linear 0.5s; }
        </style></head><body>
        <div id="outer"
             acacia-on="transitionstart transitionend transitioncancel
                        animationstart animationiteration animationend animationcancel">
            <div id="box"
                 acacia-on="transitionstart transitionend transitioncancel"
                 acacia-on-stop="transitionstart transitionend transitioncancel"></div>
            <div id="spin"></div>
            <div id="muted"
                 acacia-on-stop="animationstart animationiteration animationend animationcancel">
                <div id="blocked"></div>
            </div>
        </div>
        </body></html>"#,
    );
    let box_node = h.node("#box");
    let outer_node = h.node("#outer");
    let spin_node = h.node("#spin");
    let opacity_subj = opacity_id().get();
    let fade_subj = UiActionId::from_name("fade").get();

    // 1. Delayed transition emits Start on transitionrun (mount) and End at 1.5s;
    //    stop-propagation blocks #outer from hearing #box.
    h.set_class("#box", "dim", true);
    assert_eq!(
        h.step(0.1),
        [(box_node, UiEventId::Transition, UiEventPhase::Start, opacity_subj)]
    );
    assert_eq!(h.step(0.5), []);
    assert_eq!(h.step(0.5), []);
    assert_eq!(
        h.step(0.6),
        [(box_node, UiEventId::Transition, UiEventPhase::End, opacity_subj)]
    );
    assert_eq!(h.step(0.5), []);

    // 2. Canceling an underway transition (removing transition mid-flight) emits Cancel and starts no new track.
    h.set_class("#box", "faint", true);
    assert_eq!(
        h.step(0.0),
        [(box_node, UiEventId::Transition, UiEventPhase::Start, opacity_subj)]
    );
    assert_eq!(h.step(0.6), []);
    h.set_class("#box", "notr", true);
    h.set_class("#box", "faint", false);
    h.set_class("#box", "dim", false);
    assert_eq!(
        h.step(0.0),
        [(box_node, UiEventId::Transition, UiEventPhase::Cancel, opacity_subj)]
    );

    // 3. Animation held by immediate style past its delay suppresses Start until released (bubbling to #outer);
    //    #blocked is stopped by #muted's acacia-on-stop="animationstart ..." and publishes nothing.
    h.set_class("#blocked", "on", true);
    h.set_class("#spin", "on", true);
    assert_eq!(h.step(0.1), []);
    let spin_el = h.element("#spin");
    let canvas = h.canvas;
    h.world_mut()
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .unwrap()
        .write_style_now(
            spin_el,
            opacity_id(),
            &UiPropertyValue::new(UiPropertyValueData::Number(0.8)),
        )
        .unwrap();
    assert_eq!(h.step(0.5), []);
    assert_close(h.opacity("#spin"), 0.8);

    h.world_mut()
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .unwrap()
        .live_node_mut(spin_node)
        .unwrap()
        .clear_style(opacity_id())
        .unwrap();
    assert_eq!(
        h.step(0.1),
        [
            (spin_node, UiEventId::Animation, UiEventPhase::Start, fade_subj),
            (outer_node, UiEventId::Animation, UiEventPhase::Start, fade_subj),
        ]
    );
    assert_eq!(
        h.step(0.9),
        [
            (spin_node, UiEventId::Animation, UiEventPhase::End, fade_subj),
            (outer_node, UiEventId::Animation, UiEventPhase::End, fade_subj),
        ]
    );
}

#[test]
fn screen_space_ui_keeps_animating_while_world_space_ui_freezes_at_game_scale_zero() {
    let ui_clock = ClockId::new("ui").unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(UiPlugin);
    app.add_plugin(TweenPlugin::default());

    let doc_bytes = acacia_ui_mount::test_support::compiled_bytes(
        r#"<html><head><style>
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
            server.load_from_bytes::<CompiledUiDocument>(screen_doc_id, &doc_bytes),
            server.load_from_bytes::<CompiledUiDocument>(world_doc_id, &doc_bytes),
            server.load_from_bytes::<CompiledUiDocument>(custom_doc_id, &doc_bytes),
        )
    };

    let make_canvas = |doc, mode, placement, clock| UICanvas {
        document: doc,
        mode,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: PRIMARY_WINDOW_ID,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: placement,
        reference_resolution: [800.0, 600.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [4.0, 3.0],
        depth_test: true,
        face_camera: false,
        clock,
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
        let time = app.world.resource_mut::<Time>();
        time.add_clock(ui_clock).unwrap();
        time.set_clock_scale(ui_clock, 2.0).unwrap();
        time.set_scale(0.0).unwrap();
    }

    app.update();
    app.world.resource_mut::<Time>().advance_seconds_before_schedule(0.25);
    app.update();

    let opacity_of = |entity| {
        let store = app.world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let node = state.element_handle("box").unwrap();
        state.style(state.resolve(node).unwrap()).opacity
    };
    assert_close(opacity_of(world_e), 0.0);
    assert_close(opacity_of(screen_e), 0.25);
    assert_close(opacity_of(custom_e), 0.5);
}

#[test]
fn on_demand_frame_demand_tracks_running_ui_tracks_and_stops_when_settled() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #anim { opacity: 1; animation: fade 1s linear 0.5s; }
        </style></head><body><div id="anim"></div></body></html>"#,
    );
    let ask = |h: &mut UiAppHarness, dt: f32| {
        let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
        demand.take_work();
        h.world_mut().insert_resource(demand.clone());
        h.step(dt);
        demand.take_work().render
    };
    assert!(ask(&mut h, 0.25), "waiting out delay still asks");
    assert!(ask(&mut h, 0.75), "running asks");
    assert!(!ask(&mut h, 1.0), "finished stops asking");
}

#[test]
fn post_input_checked_transition_paints_start_value_before_advancing() {
    let mut app = App::new();
    app.add_resource(Time::new());
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..Default::default()
    });
    app.add_plugin(acacia_input::InputPlugin);
    app.add_plugin(UiPlugin);
    app.add_plugin(TweenPlugin::default());

    let doc = acacia_ui_mount::test_support::compile(
        r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
        #t { width: 20px; height: 20px; background-color: transparent; transition: background-color 1s linear; }
        #t:checked { background-color: red; }
        </style></head><body><input id="t" type="checkbox"></body></html>"#,
    );
    let state = acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_shared(
        Arc::new(doc),
        None,
        acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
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
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas {
            document: Handle::new(AssetId::new()),
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [2.0, 2.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );
    app.world.resource_mut::<UiDocumentStore>().insert(canvas, state);
    app.update();

    let send_pointer = |app: &mut App, pressed: bool| {
        let buttons: &[&str] = if pressed { &["LeftButton"] } else { &[] };
        acacia_ui_input::test_support::drive_window_pointer(&mut app.world, [10.0, 10.0], buttons);
        app.update();
    };

    send_pointer(&mut app, true);
    send_pointer(&mut app, false);

    let bg = {
        let store = app.world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.dom().query_selector("#t").unwrap();
        assert!(state.is_checked(node));
        state.style(node).background_color
    };
    assert!(
        bg.a < 0.01,
        "checked interaction frame must paint start color, got {bg:?}"
    );

    app.world
        .resource_mut::<Time>()
        .advance_before_schedule(Duration::from_millis(500));
    app.update();

    let halfway = {
        let store = app.world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.dom().query_selector("#t").unwrap();
        state.style(node).background_color
    };
    assert!(
        (halfway.r - 0.5).abs() < 0.02 && (halfway.a - 0.5).abs() < 0.02,
        "got {halfway:?}"
    );
}

#[test]
fn script_tween_ui_methods_write_fill_and_stroke_and_respect_layer_precedence() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes anim { from { opacity: 0.2; } to { opacity: 0.2; } }
        #target {
            opacity: 1;
            translate: 0px 0px;
            fill: rgb(0, 0, 0);
            -webkit-text-stroke-width: 0px;
            -webkit-text-stroke-color: rgb(0, 0, 0);
            animation: anim 2s linear;
            transition: opacity 2s linear;
        }
        </style></head><body><div id="target">A</div></body></html>"#,
    );

    let el = h.element("#target");
    let canvas = h.canvas;
    // CssAnimation sets 0.2 while active.
    assert_close(h.opacity("#target"), 0.2);

    // Ergonomic script API tweens Fill, TextStrokeWidth, TextStrokeColor, Translate, and Opacity.
    let fill_h = Tween::ui_color(
        h.world_mut(),
        canvas,
        el,
        prop("fill"),
        Color::new(1.0, 0.0, 0.0, 1.0),
        1.0,
        TweenSettings::default(),
    )
    .unwrap();
    let stroke_w = Tween::ui_float(
        h.world_mut(),
        canvas,
        el,
        prop("-webkit-text-stroke-width"),
        4.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap();
    let stroke_c = Tween::ui_color(
        h.world_mut(),
        canvas,
        el,
        prop("-webkit-text-stroke-color"),
        Vec4::new(0.0, 1.0, 0.0, 1.0),
        1.0,
        TweenSettings::default(),
    )
    .unwrap();
    let pos_h = Tween::ui_vector2(
        h.world_mut(),
        canvas,
        el,
        prop("translate"),
        Vec2::new(40.0, 20.0),
        1.0,
        TweenSettings::default(),
    )
    .unwrap();
    let op_h = Tween::ui_float(
        h.world_mut(),
        canvas,
        el,
        opacity_id(),
        0.8,
        1.0,
        TweenSettings::default(),
    )
    .unwrap();

    h.step(0.5);
    // Script tween overrides CSS animation (`opacity` ~ 0.9 between captured 1/immediate? captured 0.2->0.8 => 0.5).
    let style = h
        .world()
        .resource::<UiDocumentStore>()
        .get(canvas)
        .unwrap()
        .style(h.node("#target"))
        .clone();
    assert_close(style.opacity, 0.5);
    assert_close(style.text_stroke_width, 2.0);
    assert_eq!(style.translate.x, acacia_ui_style::LengthPercentage::Px(20.0));
    let acacia_ui_style::SvgPaint::Color(fill) = style.fill else {
        panic!("fill is {:?}, not an explicit colour", style.fill);
    };
    assert_close(fill.r, 0.735357);
    assert_close(style.text_stroke_color.resolve(style.color).g, 0.735357);

    // Higher Timeline layer overrides both Script & CSS layers until cleared.
    let motion_host = h.world().resource::<UiMotionPort>().host();
    let backend = h.world().resource::<UiPropertyPort>().backend();
    let op_target = UiAnimTarget::Longhand(opacity_id());
    motion_host.set_timeline_override(h.world_mut(), canvas, el, &op_target, true);
    backend
        .write_layer_value(h.world_mut(), canvas, el, &op_target, Value::Float(0.95), true)
        .unwrap();
    assert_close(h.opacity("#target"), 0.95);

    // Clearing Timeline & killing Script restores control cleanly to CSS animation (0.2).
    motion_host.set_timeline_override(h.world_mut(), canvas, el, &op_target, false);
    op_h.kill(h.world_mut()).unwrap();
    let target_node = h.node("#target");
    h.world_mut()
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .unwrap()
        .live_node_mut(target_node)
        .unwrap()
        .clear_style(opacity_id())
        .unwrap();
    h.step(0.25);
    assert_close(h.opacity("#target"), 0.2);

    h.step(0.5);
    assert!(!fill_h.is_active(h.world()));
    assert!(!stroke_w.is_active(h.world()));
    assert!(!stroke_c.is_active(h.world()));
    assert!(!pos_h.is_active(h.world()));
}

#[test]
fn delay_interruption_emits_transition_cancel_and_animation_iteration_emits_update() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        #tr { opacity: 1; transition: opacity 1s linear 0.5s; }
        #tr.dim { opacity: 0; }
        @keyframes pulse { from { opacity: 0; } to { opacity: 1; } }
        #multi, #frac, #single, #neg { opacity: 1; }
        #multi.on { animation: pulse 1s linear 3; }
        #frac.on { animation: pulse 1s linear 2.5; }
        #single.on { animation: pulse 1s linear 1; }
        #neg.on { animation: pulse 1s linear -1.5s 3; }
        </style></head><body>
        <div id="tr" acacia-on="transitionstart transitionend transitioncancel"></div>
        <div id="multi" acacia-on="animationstart animationiteration animationend animationcancel"></div>
        <div id="frac" acacia-on="animationstart animationiteration animationend animationcancel"></div>
        <div id="single" acacia-on="animationstart animationiteration animationend animationcancel"></div>
        <div id="neg" acacia-on="animationstart animationiteration animationend animationcancel"></div>
        </body></html>"#,
    );

    let tr_node = h.node("#tr");
    let multi_node = h.node("#multi");
    let frac_node = h.node("#frac");
    let single_node = h.node("#single");
    let neg_node = h.node("#neg");
    let op_subj = opacity_id().get();
    let pulse_subj = UiActionId::from_name("pulse").get();

    // Delayed transition fires Start on mount (transitionrun) and Cancel when interrupted before delay expires.
    h.set_class("#tr", "dim", true);
    assert_eq!(
        h.step(0.0),
        [(tr_node, UiEventId::Transition, UiEventPhase::Start, op_subj)]
    );
    assert_eq!(h.step(0.2), []);
    h.set_class("#tr", "dim", false);
    assert_eq!(
        h.step(0.0),
        [
            (tr_node, UiEventId::Transition, UiEventPhase::Cancel, op_subj),
            (tr_node, UiEventId::Transition, UiEventPhase::Start, op_subj),
        ]
    );
    h.set_class("#tr", "dim", true);
    assert_eq!(
        h.step(0.0),
        [
            (tr_node, UiEventId::Transition, UiEventPhase::Cancel, op_subj),
            (tr_node, UiEventId::Transition, UiEventPhase::Start, op_subj),
        ]
    );

    // Multi-iteration and fractional-iteration animations emit Update per iteration boundary (not on End).
    h.set_class("#multi", "on", true);
    h.set_class("#frac", "on", true);
    h.set_class("#single", "on", true);
    h.set_class("#neg", "on", true);
    let t0 = h.step(0.0);
    assert!(t0.contains(&(multi_node, UiEventId::Animation, UiEventPhase::Start, pulse_subj)));
    assert!(t0.contains(&(frac_node, UiEventId::Animation, UiEventPhase::Start, pulse_subj)));
    assert!(t0.contains(&(single_node, UiEventId::Animation, UiEventPhase::Start, pulse_subj)));
    assert!(t0.contains(&(neg_node, UiEventId::Animation, UiEventPhase::Start, pulse_subj)));
    assert!(!t0.iter().any(|ev| ev.2 == UiEventPhase::Update));

    // At t = 1.0: multi & frac complete iteration 0 -> Update; single completes -> End (no Update);
    // neg started at 1.5 so at t = 1.0 local = 2.5 -> iteration 2 Update!
    let t1 = h.step(1.0);
    assert!(t1.contains(&(multi_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));
    assert!(t1.contains(&(frac_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));
    assert!(t1.contains(&(single_node, UiEventId::Animation, UiEventPhase::End, pulse_subj)));
    assert!(!t1.contains(&(single_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));
    assert!(t1.contains(&(neg_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));

    // At t = 1.5: neg reaches 3.0 -> End (no extra Update).
    let t15 = h.step(0.5);
    assert!(t15.contains(&(neg_node, UiEventId::Animation, UiEventPhase::End, pulse_subj)));
    assert!(!t15.contains(&(neg_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));

    // At t = 2.0: multi & frac hit iteration 2 -> Update.
    let t2 = h.step(0.5);
    assert!(t2.contains(&(multi_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));
    assert!(t2.contains(&(frac_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));

    // At t = 2.5: frac ends cleanly with NO Update coinciding with End.
    let t25 = h.step(0.5);
    assert!(t25.contains(&(frac_node, UiEventId::Animation, UiEventPhase::End, pulse_subj)));
    assert!(!t25.contains(&(frac_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));

    // At t = 3.0: multi ends cleanly with NO Update coinciding with End.
    let t3 = h.step(0.5);
    assert!(t3.contains(&(multi_node, UiEventId::Animation, UiEventPhase::End, pulse_subj)));
    assert!(!t3.contains(&(multi_node, UiEventId::Animation, UiEventPhase::Update, pulse_subj)));
}

#[test]
fn css_material_transitions_keyframes_restore_and_script_tween_precedence() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        #box { width: 10px; height: 10px; -acacia-material-mix: 1; transition: -acacia-material-mix 1s linear; }
        #box.off { -acacia-material-mix: 0; }
        #box.held { -acacia-material-mix: 1; }
        @keyframes pulse_mix { 0% { -acacia-material-mix: 0.2; } 100% { -acacia-material-mix: 0.8; } }
        #absent { width: 10px; height: 10px; animation: pulse_mix 1s linear; }
        </style></head><body><div id="box"></div><div id="absent"></div></body></html>"#,
    );

    let read_mix = |h: &UiAppHarness, selector: &str| {
        let node = h.node(selector);
        h.world()
            .resource::<UiDocumentStore>()
            .get(h.canvas)
            .unwrap()
            .style(node)
            .material_properties
            .get("mix")
            .cloned()
    };

    // Frame 0 `@keyframes` samples 0% (`0.2`) onto `#absent`, which had no base `material-mix`.
    assert_eq!(read_mix(&h, "#absent"), Some(Value::from_f32(0.2)));

    // Delayed transition on `material-mix` samples at 0.5s cleanly.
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

    // Script TweenTarget::ui_material_float reserves & suppresses concurrent CSS transitions on `material-mix`.
    let canvas = h.canvas;
    let box_el = h.element("#box");
    let mat_tween = TweenTarget::ui_material_float(canvas, box_el, "mix").unwrap();
    let clip = acacia_tween::TweenClip::to(mat_tween, 0.4, 1.0, TweenSettings::default())
        .unwrap()
        .play(h.world_mut())
        .unwrap();
    h.step(0.5);
    let Some(Value::Float(held)) = read_mix(&h, "#box") else {
        panic!("expected script material-mix");
    };
    assert!((held - 0.2).abs() < 1e-4, "expected 0.2, got {held}");
    h.set_class("#box", "off", false);
    h.step(0.5);
    let Some(Value::Float(final_mix)) = read_mix(&h, "#box") else {
        panic!("expected final script material-mix");
    };
    assert!((final_mix - 0.4).abs() < 1e-4, "expected 0.4, got {final_mix}");
    assert!(!clip.is_active(h.world()));
}

#[test]
fn css_transition_and_animation_audio_cues_fire_without_data_on() {
    use std::sync::{Arc, Mutex};

    use acacia_ui_api::audio_cue::{AudioCueSource, UiAudioCuePlayer, UiAudioCuePort, UiAudioCueRequest};

    type CueCall = (u32, UiEventId, UiEventPhase, AudioCueSource);

    #[derive(Clone, Default)]
    struct TweenCueProbe(Arc<Mutex<Vec<CueCall>>>);

    impl UiAudioCuePort for TweenCueProbe {
        fn play(&mut self, _world: &World, request: UiAudioCueRequest<'_>) {
            self.0
                .lock()
                .unwrap()
                .push((request.node, request.event, request.phase, request.source.clone()));
        }
    }

    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        #box {
            width: 10px;
            height: 10px;
            opacity: 1;
            transition: opacity 1s linear;
            -acacia-audio-cue-transitionstart: url("sfx/t_start.wav");
            -acacia-audio-cue-transitionend: url("sfx/t_end.wav");
        }
        #box.dim { opacity: 0; }
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #spin { width: 10px; height: 10px; }
        #spin.on {
            animation: fade 1s linear;
            -acacia-audio-cue-animationstart: url("sfx/a_start.wav");
            -acacia-audio-cue-animationend: url("sfx/a_end.wav");
        }
        #plain { width: 10px; height: 10px; opacity: 1; transition: opacity 1s linear; }
        #plain.dim { opacity: 0; }
        </style></head><body><div id="box"></div><div id="spin"></div><div id="plain"></div></body></html>"#,
    );
    let probe = TweenCueProbe::default();
    h.world_mut().resource_mut::<UiAudioCuePlayer>().set_port(probe.clone());
    h.step(0.0);
    probe.0.lock().unwrap().clear();

    let box_node = h.node("#box");
    let spin_node = h.node("#spin");
    let plain_node = h.node("#plain");

    h.set_class("#box", "dim", true);
    h.set_class("#spin", "on", true);
    h.set_class("#plain", "dim", true);

    h.step(0.1);
    let started: Vec<CueCall> = std::mem::take(&mut *probe.0.lock().unwrap());
    assert_eq!(
        started.len(),
        2,
        "expected Transition::Start and Animation::Start cues, got {started:?}"
    );
    assert!(started.iter().any(|c| {
        c.0 == box_node
            && c.1 == UiEventId::Transition
            && c.2 == UiEventPhase::Start
            && c.3 == AudioCueSource::Url("sfx/t_start.wav".into())
    }));
    assert!(started.iter().any(|c| {
        c.0 == spin_node
            && c.1 == UiEventId::Animation
            && c.2 == UiEventPhase::Start
            && c.3 == AudioCueSource::Url("sfx/a_start.wav".into())
    }));

    h.step(1.0);
    let ended: Vec<CueCall> = std::mem::take(&mut *probe.0.lock().unwrap());
    assert_eq!(
        ended.len(),
        2,
        "expected Transition::End and Animation::End cues, got {ended:?}"
    );
    assert!(ended.iter().any(|c| {
        c.0 == box_node
            && c.1 == UiEventId::Transition
            && c.2 == UiEventPhase::End
            && c.3 == AudioCueSource::Url("sfx/t_end.wav".into())
    }));
    assert!(ended.iter().any(|c| {
        c.0 == spin_node
            && c.1 == UiEventId::Animation
            && c.2 == UiEventPhase::End
            && c.3 == AudioCueSource::Url("sfx/a_end.wav".into())
    }));
    assert!(h.motion_actions().iter().all(|r| r.0 != plain_node));
}

#[test]
fn timeline_layer_persists_across_restyle_script_and_css_and_yields_back_on_release() {
    let mut h = UiAppHarness::new(
        r#"<html><head><style>
        @keyframes pulse { 0% { opacity: 0.2; } 100% { opacity: 0.8; } }
        #base { width: 40px; height: 20px; opacity: 0.3; transition: width 1s linear; }
        #base.wide { width: 120px; }
        #anim { width: 40px; height: 20px; animation: pulse 1s linear infinite; }
        </style></head><body><div id="base"></div><div id="anim"></div></body></html>"#,
    );

    let canvas = h.canvas;
    let base_el = h.element("#base");
    let anim_el = h.element("#anim");
    let op_target = UiAnimTarget::Longhand(opacity_id());
    let width_id = acacia_ui_style::longhand_id("width").unwrap();
    let width_target = UiAnimTarget::Longhand(width_id);

    let motion_host = h.world().resource::<UiMotionPort>().host();
    let backend = h.world().resource::<UiPropertyPort>().backend();

    // 1. Timeline overrides base opacity and holds through concurrent restyles & script writes.
    motion_host.set_timeline_override(h.world_mut(), canvas, base_el, &op_target, true);
    backend
        .write_layer_value(h.world_mut(), canvas, base_el, &op_target, Value::Float(0.92), true)
        .unwrap();
    assert_close(h.opacity("#base"), 0.92);

    // Concurrent CSS restyle (class toggle) + Script immediate write must not clobber Timeline.
    h.set_class("#base", "wide", true);
    backend
        .write_script_value(
            h.world_mut(),
            canvas,
            base_el,
            opacity_id(),
            acacia_ui_api::motion::UiPropertyValueShape::Number,
            Value::Float(0.55),
        )
        .unwrap();
    assert_close(h.opacity("#base"), 0.92);
    h.step(0.5);
    assert_close(h.opacity("#base"), 0.92);

    // Release Timeline: Script's underlying value (0.55) resumes cleanly on the settled frame!
    motion_host.set_timeline_override(h.world_mut(), canvas, base_el, &op_target, false);
    h.step(0.0);
    assert_close(h.opacity("#base"), 0.55);

    // Clear Script override: base CSS style (0.3) resumes cleanly!
    let base_node = h.node("#base");
    h.world_mut()
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .unwrap()
        .live_node_mut(base_node)
        .unwrap()
        .clear_style(opacity_id())
        .unwrap();
    h.step(0.0);
    assert_close(h.opacity("#base"), 0.3);

    // 2. Timeline overrides an active CSS transition and yields back cleanly.
    // Finish settling #base.wide at 120px first so reversing starts a full 1s transition.
    h.step(1.0);
    assert_close(h.width_px("#base"), 120.0);
    h.set_class("#base", "wide", false);
    h.step(0.0);
    h.step(0.25);
    let mid_width = h.width_px("#base");
    assert!(mid_width > 40.0 && mid_width < 120.0);

    motion_host.set_timeline_override(h.world_mut(), canvas, base_el, &width_target, true);
    backend
        .write_layer_value(h.world_mut(), canvas, base_el, &width_target, Value::Float(250.0), true)
        .unwrap();
    h.step(0.25);
    assert_close(h.width_px("#base"), 250.0);
    motion_host.set_timeline_override(h.world_mut(), canvas, base_el, &width_target, false);
    h.step(0.25);
    let resumed_width = h.width_px("#base");
    assert!(
        resumed_width < mid_width && resumed_width > 40.0,
        "transition should resume toward 40px, got {resumed_width} (mid was {mid_width})"
    );

    // Releasing a timeline override after the transition completes must snap straight
    // back to base style (40px) rather than starting a spurious transition from 250px.
    h.step(0.5);
    assert_close(h.width_px("#base"), 40.0);
    motion_host.set_timeline_override(h.world_mut(), canvas, base_el, &width_target, true);
    backend
        .write_layer_value(h.world_mut(), canvas, base_el, &width_target, Value::Float(250.0), true)
        .unwrap();
    h.step(0.05);
    assert_close(h.width_px("#base"), 250.0);
    motion_host.set_timeline_override(h.world_mut(), canvas, base_el, &width_target, false);
    h.step(0.05);
    assert_close(h.width_px("#base"), 40.0);

    // 3. Timeline overrides active @keyframes animation and yields back to the advancing animation.
    motion_host.set_timeline_override(h.world_mut(), canvas, anim_el, &op_target, true);
    backend
        .write_layer_value(h.world_mut(), canvas, anim_el, &op_target, Value::Float(0.11), true)
        .unwrap();
    h.step(0.25);
    assert_close(h.opacity("#anim"), 0.11);
    motion_host.set_timeline_override(h.world_mut(), canvas, anim_el, &op_target, false);
    h.step(0.25);
    let resumed_op = h.opacity("#anim");
    assert!(
        (resumed_op - 0.11).abs() > 0.05 && resumed_op > 0.2,
        "CSS @keyframes should resume advancing once timeline releases, got {resumed_op}"
    );
}
