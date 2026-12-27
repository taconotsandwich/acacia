use super::*;

fn choose(app: &mut App, entity: acacia_core::Entity, key: &str) {
    press(app, entity, "game-profile");
    let list = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let list = document.element_handle(&app.world, "game-profile-options").unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, list).unwrap()).node
    };
    acacia_ui_mount::engine::document_from_world(&mut app.world, entity)
        .get_element(list)
        .unwrap()
        .set_scroll_offset([0.0, 10000.0].into())
        .unwrap();
    run_until_idle(app);
    let option = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "game-profile-options").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                "game-profile-option",
            )
            .unwrap_or_else(|| {
                panic!("missing {key}; rows {:?}", activity::rows(app, entity, "game-profiles"));
            })
    };
    click_at(app, hierarchy::center(app, entity, option));
    assert!(!popup_open(app, entity));
}

fn edit(app: &mut App, entity: acacia_core::Entity, field: &str, value: &str) {
    let source = activity::source(app, entity, field);
    type_field(app, entity, &source, value);
}

#[test]
fn custom_size_controls_refuse_bad_values_then_add_edit_and_remove() {
    let (_temp, mut app, thread, entity) = project(&[]);
    activity::show(&mut app, "game-view");
    choose(&mut app, entity, "add");
    edit(&mut app, entity, "game-custom-label", "Square");
    edit(&mut app, entity, "game-custom-width", "0");
    edit(&mut app, entity, "game-custom-height", "512");
    press(&mut app, entity, "game-custom-save");
    assert!(text(&app, entity, "game-custom-error").contains("1 and 4096"));
    assert_eq!(profile_index(&thread), 0);
    edit(&mut app, entity, "game-custom-width", "512");
    press(&mut app, entity, "game-custom-save");
    assert_eq!(profile_index(&thread), 12);
    assert_eq!(text(&app, entity, "game-profile-value"), "Square (512 x 512)");
    choose(&mut app, entity, "edit");
    edit(&mut app, entity, "game-custom-label", "Square edited");
    edit(&mut app, entity, "game-custom-width", "1024");
    edit(&mut app, entity, "game-custom-height", "1024");
    press(&mut app, entity, "game-custom-save");
    assert_eq!(text(&app, entity, "game-profile-value"), "Square edited (1024 x 1024)");
    choose(&mut app, entity, "remove");
    assert_eq!(profile_index(&thread), 0);
    assert_eq!(text(&app, entity, "game-profile-value"), "Free");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn scale_uses_physical_pixels_while_surface_measurement_stays_at_the_stage_size() {
    use acacia_editor::presentation::{GameViewSize, game_view::GameViewScale};
    let (_temp, mut app, thread, entity) = project(&[]);
    activity::show(&mut app, "game-view");
    app.world
        .resource_mut::<Windows>()
        .get_mut(PRIMARY_WINDOW_ID)
        .unwrap()
        .scale_factor = 2.0;
    thread
        .handle()
        .with_session(|session| {
            session
                .upsert_game_view_custom(
                    None,
                    "Square",
                    GameViewSize::Fixed {
                        width: 512,
                        height: 512,
                    },
                )
                .unwrap();
            session.set_game_view_scale(GameViewScale::Pixels(1.0)).unwrap();
        })
        .unwrap();
    run_until_idle(&mut app);
    let stage = rect(&app, entity, "game-stage");
    for (scale, expected_width) in [(1.0, 256.0), (2.0, 512.0), (5.0, 1280.0)] {
        thread
            .handle()
            .with_session(move |session| session.set_game_view_scale(GameViewScale::Pixels(scale)))
            .unwrap()
            .unwrap();
        run_until_idle(&mut app);
        assert_eq!(rect(&app, entity, "game-input").width.get(), expected_width);
        let surfaces = app.world.resource::<EditorSurfaces>();
        let target = surfaces
            .targets
            .iter()
            .find(|target| target.kind == acacia_editor_ui::surfaces::SurfaceKind::GameView)
            .unwrap();
        assert_eq!([target.width, target.height], [stage.width.get(), stage.height.get()]);
    }
    press(&mut app, entity, "game-scale-fit");
    assert_eq!(
        thread.handle().read().snapshot.presentation.game_view.scale,
        GameViewScale::Fit
    );
    let fitted = rect(&app, entity, "game-input");
    assert!(fitted.width.get() <= stage.width.get() + 1.0);
    assert!(fitted.height.get() <= stage.height.get() + 1.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn integer_scale_button_toggles_integer_fit_and_formats_whole_multiple() {
    use acacia_editor::presentation::{GameViewSize, game_view::GameViewScale};
    let (_temp, mut app, thread, entity) = project(&[]);
    activity::show(&mut app, "game-view");
    thread
        .handle()
        .with_session(|session| {
            session
                .upsert_game_view_custom(None, "Tiny", GameViewSize::Fixed { width: 160, height: 90 })
                .unwrap();
        })
        .unwrap();
    run_until_idle(&mut app);

    let scale_label = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_binding(document, acacia_ui_api::UIBindingId::from_name("game-scale-label"))
            .unwrap()
            .unwrap()
            .as_text()
            .unwrap()
            .to_owned()
    };

    assert_eq!(scale_label(&app), "Fit");
    assert!(!state(&app, entity, "game-scale-integer").2);

    press(&mut app, entity, "game-scale-integer");
    assert_eq!(
        thread.handle().read().snapshot.presentation.game_view.scale,
        GameViewScale::IntegerFit
    );
    assert!(state(&app, entity, "game-scale-integer").2);
    let label = scale_label(&app);
    assert!(
        label.ends_with('x') && label[..label.len() - 1].chars().all(|c| c.is_ascii_digit()),
        "IntegerFit formats whole multiple, got {label:?}"
    );
    let factor: f32 = label[..label.len() - 1].parse().unwrap();
    assert!(factor >= 1.0);
    assert_eq!(rect(&app, entity, "game-input").width.get(), 160.0 * factor);

    // Clicking again toggles back to Fit.
    press(&mut app, entity, "game-scale-integer");
    assert_eq!(
        thread.handle().read().snapshot.presentation.game_view.scale,
        GameViewScale::Fit
    );
    assert!(!state(&app, entity, "game-scale-integer").2);
    assert_eq!(scale_label(&app), "Fit");

    // Re-enable IntegerFit then verify #game-scale-fit resets to Fit.
    press(&mut app, entity, "game-scale-integer");
    assert_eq!(
        thread.handle().read().snapshot.presentation.game_view.scale,
        GameViewScale::IntegerFit
    );
    press(&mut app, entity, "game-scale-fit");
    assert_eq!(
        thread.handle().read().snapshot.presentation.game_view.scale,
        GameViewScale::Fit
    );
    assert_eq!(scale_label(&app), "Fit");

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
