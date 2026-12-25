use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::script_commands;
use acacia_ui_mount::UIMediaPreferences;

use super::*;

fn text_scale() -> Result<f32, StatusCode> {
    let mut scale = f32::NAN;
    match acacia_ui_media_preferences_get_text_scale(Out::from(&mut scale)) {
        StatusCode::Ok => Ok(scale),
        status => Err(status),
    }
}

fn reduced_motion() -> Result<u8, StatusCode> {
    let mut reduced = u8::MAX;
    match acacia_ui_media_preferences_get_reduced_motion(Out::from(&mut reduced)) {
        StatusCode::Ok => Ok(reduced),
        status => Err(status),
    }
}

#[test]
fn a_script_sets_reads_and_resets_the_text_scale() {
    let mut world = setup();
    world.insert_resource(UIMediaPreferences::default());

    enter_world(&mut world, |_| {
        assert_eq!(text_scale(), Ok(1.0));
        assert_eq!(acacia_ui_media_preferences_set_text_scale(1.75), StatusCode::Ok);
        assert_eq!(text_scale(), Ok(1.75));
        assert_eq!(acacia_ui_media_preferences_reset_text_scale(), StatusCode::Ok);
        assert_eq!(text_scale(), Ok(1.0));
    })
    .unwrap();
}

#[test]
fn a_text_scale_that_is_no_finite_number_above_zero_is_refused() {
    let mut world = setup();
    world.insert_resource(UIMediaPreferences::default());

    enter_world(&mut world, |_| {
        assert_eq!(acacia_ui_media_preferences_set_text_scale(2.0), StatusCode::Ok);
        for scale in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            assert_eq!(
                acacia_ui_media_preferences_set_text_scale(scale),
                StatusCode::InvalidArgument,
                "a text scale of {scale}"
            );
            assert_eq!(peek_last_error(), "UI text scale must be finite and > 0");
        }
        assert_eq!(text_scale(), Ok(2.0), "a refused scale changes nothing");
    })
    .unwrap();
}

#[test]
fn a_script_sets_reads_and_resets_reduced_motion() {
    let mut world = setup();
    world.insert_resource(UIMediaPreferences::default());

    enter_world(&mut world, |_| {
        assert_eq!(reduced_motion(), Ok(0));
        assert_eq!(acacia_ui_media_preferences_set_reduced_motion(2), StatusCode::Ok);
        assert_eq!(reduced_motion(), Ok(1), "any value but 0 reduces motion");
        assert_eq!(acacia_ui_media_preferences_set_reduced_motion(0), StatusCode::Ok);
        assert_eq!(reduced_motion(), Ok(0));
        assert_eq!(acacia_ui_media_preferences_set_reduced_motion(1), StatusCode::Ok);
        assert_eq!(acacia_ui_media_preferences_reset_reduced_motion(), StatusCode::Ok);
        assert_eq!(reduced_motion(), Ok(0));
    })
    .unwrap();
}

#[test]
fn a_null_output_is_refused() {
    let mut world = setup();
    world.insert_resource(UIMediaPreferences::default());

    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_ui_media_preferences_get_text_scale(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_ui_media_preferences_get_reduced_motion(Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .unwrap();
}

#[test]
fn a_world_without_the_preferences_reports_them_missing() {
    let mut world = setup();

    enter_world(&mut world, |_| {
        assert_eq!(text_scale(), Err(StatusCode::InternalError));
        assert_eq!(reduced_motion(), Err(StatusCode::InternalError));
        assert_eq!(
            acacia_ui_media_preferences_set_text_scale(1.5),
            StatusCode::InternalError
        );
        assert_eq!(peek_last_error(), "UIMediaPreferences resource not found");
        assert_eq!(
            acacia_ui_media_preferences_reset_text_scale(),
            StatusCode::InternalError
        );
        assert_eq!(
            acacia_ui_media_preferences_set_reduced_motion(1),
            StatusCode::InternalError
        );
        assert_eq!(
            acacia_ui_media_preferences_reset_reduced_motion(),
            StatusCode::InternalError
        );
    })
    .unwrap();
}

#[test]
fn a_deferred_write_reads_back_at_once_and_reaches_the_world_when_applied() {
    let mut world = setup();
    let mut preferences = UIMediaPreferences::default();
    preferences.set_reduced_motion(true);
    world.insert_resource(preferences);

    let commands = enter_world(&mut world, |_| {
        script_commands::begin_script_overlay();
        script_commands::enter_deferred();
        assert_eq!(acacia_ui_media_preferences_set_text_scale(1.5), StatusCode::Ok);
        assert_eq!(acacia_ui_media_preferences_reset_reduced_motion(), StatusCode::Ok);
        assert_eq!(
            acacia_ui_media_preferences_set_text_scale(-1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(text_scale(), Ok(1.5), "the script reads what it set");
        assert_eq!(reduced_motion(), Ok(0));
        let commands = script_commands::take_commands();
        script_commands::exit_deferred();
        script_commands::end_script_overlay();
        commands
    })
    .unwrap();

    assert_eq!(commands.len(), 2, "a refused write queues nothing");
    assert_eq!(world.resource::<UIMediaPreferences>().text_scale(), 1.0);
    assert_eq!(
        script_commands::apply_core_commands(&mut world, commands),
        StatusCode::Ok
    );
    let preferences = *world.resource::<UIMediaPreferences>();
    assert_eq!(preferences.text_scale(), 1.5);
    assert!(!preferences.reduced_motion());
}
