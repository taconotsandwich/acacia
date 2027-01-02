use super::*;

fn set_level(app: &mut App, canvas: acacia_core::Entity, id: &str, shown: bool) {
    let toggle = source(app, canvas, id);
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
            toggle,
            acacia_core::WindowId::PRIMARY,
            UIEventKey::change(UIPropertyId::VALUE),
            acacia_ui_api::UIActionModifiers::NONE,
            UIActionPayload::new(UIActionPayloadData::Value(UIValue::Boolean(shown)))
        ));
    }
    while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut app.world).is_some() {}
    run_until_idle(app);
    run_until_idle(app);
}

/// Wheel the log a tick at a time, `lines` lines a tick, as a reader does,
/// and let the glide finish. Positive lines scroll up.
fn wheel(app: &mut App, canvas: acacia_core::Entity, ticks: usize, lines: f32) {
    let at = menus::point(app, canvas, "logs", None);
    for _ in 0..ticks {
        let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, at, &[]);
        frames.drive_wheel(
            PRIMARY_WINDOW_ID,
            acacia_window::WindowWheel {
                unit: acacia_window::WindowWheelUnit::Lines,
                phase: acacia_window::WindowWheelPhase::Moved,
                delta: [0.0, lines],
            },
        );
        app.update();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(0.08);
        app.update();
    }
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(0.3);
    run_until_idle(app);
}

/// A log wheeled up a line at a time and back down to its newest entry
/// follows again, on through a level hidden until the rest nearly fit and
/// shown again, as Slint's list judges each move of its viewport where the
/// move leaves it and keeps its offset while rows come and go above it.
#[test]
fn a_log_wheeled_back_to_its_end_follows_again() {
    let (mut app, thread, canvas) = fixture();
    // A wheel line glides for Slint's 180 ms on the app's clock.
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::info("Refreshed", "test"));
            session.push_console_entry(ConsoleEntry::warn("First warning", "test"));
            session.push_console_entry(ConsoleEntry::error("An error", "test"));
            for index in 0..30 {
                session.push_console_entry(ConsoleEntry::info(format!("Entry {index}"), "test"));
            }
            session.push_console_entry(ConsoleEntry::warn("Second warning", "test"));
            session.push_console_entry(ConsoleEntry::info("Uploaded", "test"));
            session.push_console_entry(ConsoleEntry::warn("Third warning", "test"));
            session.push_console_entry(ConsoleEntry::warn("Fourth warning", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let (position, extent) = scroll(&app, canvas);
    assert!(extent > 0.0);
    assert_eq!(position, extent);
    wheel(&mut app, canvas, 10, 1.0);
    assert!(scroll(&app, canvas).0 < extent, "the wheel scrolls up");
    wheel(&mut app, canvas, 10, -1.0);
    assert_eq!(scroll(&app, canvas).0, extent, "and back to the end");
    set_level(&mut app, canvas, "log-info", false);
    assert_eq!(rows(&app, canvas, "logs").len(), 5);
    assert!(scroll(&app, canvas).1 > 0.0, "the rest nearly fit");
    set_level(&mut app, canvas, "log-info", true);
    assert_eq!(rows(&app, canvas, "logs").len(), 37);
    thread
        .handle()
        .with_session(|session| {
            session.push_console_entry(ConsoleEntry::info("Later", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "logs").len(), 38);
    let (position, extent) = scroll(&app, canvas);
    assert!(extent > 0.0);
    assert_eq!(position, extent, "the log still follows its newest entry");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A log a reader wheeled up from its newest entry follows again once a level
/// hides so many rows that its offset is pulled back to the end of the rest,
/// as Slint's list judges that pull as a move of its viewport, and so shows
/// its newest entry when the level comes back.
#[test]
fn a_log_pulled_to_its_end_by_a_hidden_level_follows_again() {
    let (mut app, thread, canvas) = fixture();
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::warn("First warning", "test"));
            session.push_console_entry(ConsoleEntry::error("An error", "test"));
            for index in 0..30 {
                session.push_console_entry(ConsoleEntry::info(format!("Entry {index}"), "test"));
            }
            session.push_console_entry(ConsoleEntry::warn("Second warning", "test"));
            session.push_console_entry(ConsoleEntry::warn("Third warning", "test"));
            session.push_console_entry(ConsoleEntry::warn("Fourth warning", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let (position, extent) = scroll(&app, canvas);
    assert!(extent > 0.0);
    assert_eq!(position, extent);
    wheel(&mut app, canvas, 3, 1.0);
    assert!(scroll(&app, canvas).0 < extent, "the wheel scrolls up");
    set_level(&mut app, canvas, "log-info", false);
    let (position, rest) = scroll(&app, canvas);
    assert!(rest > 0.0, "the rest nearly fit");
    assert_eq!(position, rest, "the rest pull the log to their end");
    set_level(&mut app, canvas, "log-info", true);
    assert_eq!(rows(&app, canvas, "logs").len(), 35);
    assert_eq!(
        scroll(&app, canvas),
        (extent, extent),
        "the log follows its newest entry again"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A log at its newest entry stays there while a level is hidden and shown
/// again, whether the rest fit or not, as Slint's list follows the rows a
/// level brings back.
#[test]
fn a_log_following_its_newest_entry_keeps_it_through_level_toggles() {
    let (mut app, thread, canvas) = fixture();
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    show(&mut app, "log");
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(ConsoleEntry::warn("First warning", "test"));
            for index in 0..30 {
                session.push_console_entry(ConsoleEntry::info(format!("Entry {index}"), "test"));
            }
            session.push_console_entry(ConsoleEntry::error("An error", "test"));
            session.push_console_entry(ConsoleEntry::warn("Second warning", "test"));
        })
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    let (position, extent) = scroll(&app, canvas);
    assert!(extent > 0.0);
    assert_eq!(position, extent);
    for level in ["log-info", "log-warn"] {
        set_level(&mut app, canvas, level, false);
        set_level(&mut app, canvas, level, true);
        assert_eq!(rows(&app, canvas, "logs").len(), 33);
        assert_eq!(
            scroll(&app, canvas),
            (extent, extent),
            "{level} shown again, the log is at its newest entry"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A log that gains a few rows each frame while it shows, as a project's
/// start fills it, stays at its newest entry, as Slint's list follows each
/// `changed row-count` and judges its own move among that frame's rows.
#[test]
fn a_log_filled_while_it_shows_stays_at_its_newest_entry() {
    let (mut app, thread, canvas) = fixture();
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    show(&mut app, "log");
    thread.handle().with_session(|session| session.clear_console()).unwrap();
    run_until_idle(&mut app);
    for step in 0..12 {
        thread
            .handle()
            .with_session(move |session| {
                for index in 0..3 {
                    session.push_console_entry(ConsoleEntry::info(format!("Entry {step}.{index}"), "test"));
                }
            })
            .unwrap();
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
            .advance_seconds_before_schedule(0.016);
        app.update();
    }
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(rows(&app, canvas, "logs").len(), 36);
    let (position, extent) = scroll(&app, canvas);
    assert!(extent > 0.0);
    assert_eq!(position, extent, "the log follows its newest entry");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A log hidden while it moves to new rows shows its newest entry when it
/// comes back, whichever frame of that move hides it, as Slint's list keeps
/// following under a tab that is not shown.
#[test]
fn a_log_hidden_while_it_follows_shows_its_newest_entry_again() {
    for frames in 0..4 {
        let (mut app, thread, canvas) = fixture();
        app.world
            .insert_resource(acacia_app::engine::TimeState::new().into_time());
        let push = |entries: std::ops::Range<usize>| {
            thread
                .handle()
                .with_session(move |session| {
                    for index in entries {
                        session.push_console_entry(ConsoleEntry::info(format!("Entry {index}"), "test"));
                    }
                })
                .unwrap();
        };
        show(&mut app, "log");
        thread.handle().with_session(|session| session.clear_console()).unwrap();
        push(0..30);
        run_until_idle(&mut app);
        run_until_idle(&mut app);
        push(30..40);
        for _ in 0..frames {
            acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
                .advance_seconds_before_schedule(0.016);
            app.update();
        }
        show(&mut app, "assets");
        push(40..50);
        run_until_idle(&mut app);
        show(&mut app, "log");
        run_until_idle(&mut app);
        let (position, extent) = scroll(&app, canvas);
        assert!(extent > 0.0);
        assert_eq!(
            position, extent,
            "hidden after {frames} frames, the log follows its newest entry"
        );
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}

/// A log hidden for one frame while it moves to new rows, so that the move is
/// reported to a list no longer shown, follows its newest entry once it shows
/// again with more rows, as a reader made no move there.
#[test]
fn a_log_shown_again_as_its_hidden_move_is_reported_follows_its_newest_entry() {
    for frames in 0..4 {
        let (mut app, thread, canvas) = fixture();
        app.world
            .insert_resource(acacia_app::engine::TimeState::new().into_time());
        let push = |entries: std::ops::Range<usize>| {
            thread
                .handle()
                .with_session(move |session| {
                    for index in entries {
                        session.push_console_entry(ConsoleEntry::info(format!("Entry {index}"), "test"));
                    }
                })
                .unwrap();
        };
        show(&mut app, "log");
        thread.handle().with_session(|session| session.clear_console()).unwrap();
        push(0..30);
        run_until_idle(&mut app);
        run_until_idle(&mut app);
        push(30..40);
        for _ in 0..frames {
            app.update();
        }
        select(&mut app, "assets");
        app.update();
        push(40..50);
        select(&mut app, "log");
        run_until_idle(&mut app);
        run_until_idle(&mut app);
        let (position, extent) = scroll(&app, canvas);
        assert!(extent > 0.0);
        assert_eq!(
            position, extent,
            "hidden after {frames} frames, the log follows its newest entry"
        );
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}
