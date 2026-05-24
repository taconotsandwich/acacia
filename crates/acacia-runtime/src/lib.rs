use acacia_app::{App, MinimalPlugins};

pub fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

pub fn build_app() -> App {
    retain_managed_pinvoke_exports();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    add_platform_plugins(&mut app);
    add_project_plugins(&mut app);
    boot_project(&mut app);
    app
}

fn retain_managed_pinvoke_exports() {
    use std::hint::black_box;

    macro_rules! retain {
        ($symbol:path) => {
            black_box($symbol as *const () as usize);
        };
    }

    // Sentinel probed by the managed NativeLibraryResolver to confirm the
    // current process image carries the live FFI surface. Must stay in the
    // dynamic symbol table; see crates/acacia-scripting-core/src/host_marker.rs.
    retain!(acacia_scripting::acacia_ffi_main_program_marker);
    retain!(acacia_scripting::acacia_clear_error);
    retain!(acacia_scripting::acacia_get_last_error);
    retain!(acacia_scripting::ffi::script::acacia_field_map_load);
    retain!(acacia_scripting::ffi::script::acacia_script_register_type);
    retain!(acacia_scripting::ffi::script::acacia_script_register_field_blob);
    retain!(acacia_scripting::ffi::script::acacia_script_get_dynamic_field);
    retain!(acacia_scripting::ffi::script::acacia_script_set_dynamic_field);
    retain!(acacia_scripting::ffi::script::acacia_script_set_execution_order);
    retain!(acacia_scripting::ffi::script::acacia_script_set_required_components);
    retain!(acacia_scripting::ffi::script::acacia_script_set_disallow_multiple);
    retain!(acacia_scripting::ffi::data_asset::acacia_data_register_type);
    retain!(acacia_scripting::ffi::persistence::acacia_options_load);
    retain!(acacia_scripting::ffi::persistence::acacia_options_save);
    retain!(acacia_scripting::ffi::persistence::acacia_options_reset);
    retain!(acacia_scripting::ffi::persistence::acacia_save_write);
    retain!(acacia_scripting::ffi::persistence::acacia_save_read);
    retain!(acacia_scripting::ffi::persistence::acacia_save_list_slots);
    retain!(acacia_scripting::ffi::persistence::acacia_save_delete);
    retain!(acacia_scripting::ffi::persistence::acacia_save_exists);
    retain!(acacia_scripting::ffi::persistence::acacia_save_write_async);
    retain!(acacia_scripting::ffi::persistence::acacia_save_read_async);
    retain!(acacia_scripting::ffi::persistence::acacia_save_list_slots_async);
    retain!(acacia_scripting::ffi::persistence::acacia_save_delete_async);
    retain!(acacia_scripting::ffi::persistence::acacia_save_exists_async);
    retain!(acacia_scripting::ffi::persistence::acacia_save_async_is_complete);
    retain!(acacia_scripting::ffi::persistence::acacia_save_async_dispose);
    retain!(acacia_scripting::ffi::persistence::acacia_save_async_take);

    retain!(acacia_scripting::ffi::debug::acacia_debug_log);
    retain!(acacia_scripting::ffi::time::acacia_time_get_elapsed);

    retain!(acacia_scripting::ffi::entity::acacia_entity_is_alive);
    retain!(acacia_scripting::ffi::name::acacia_entity_get_name);
    retain!(acacia_scripting::ffi::name::acacia_entity_set_name);
    retain!(acacia_scripting::ffi::active::acacia_entity_get_active);
    retain!(acacia_scripting::ffi::active::acacia_entity_set_active);
    retain!(acacia_scripting::ffi::active::acacia_entity_get_active_in_hierarchy);
    retain!(acacia_scripting::ffi::hierarchy::acacia_entity_get_parent);
    retain!(acacia_scripting::ffi::hierarchy::acacia_entity_set_parent);
    retain!(acacia_scripting::ffi::hierarchy::acacia_entity_remove_parent);
    retain!(acacia_scripting::ffi::hierarchy::acacia_entity_get_child_count);
    retain!(acacia_scripting::ffi::hierarchy::acacia_entity_get_child);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_get_transform_3d);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_set_transform_3d);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_get_position_3d);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_set_position_3d);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_get_global_transform_3d);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_get_global_position_3d);
    retain!(acacia_scripting::ffi::transform3d::acacia_entity_get_global_rotation_3d);
    retain!(acacia_scripting::ffi::transform_2d::acacia_entity_get_transform_2d);
    retain!(acacia_scripting::ffi::transform_2d::acacia_entity_set_transform_2d);
    retain!(acacia_scripting::ffi::transform_2d::acacia_entity_get_position_2d);
    retain!(acacia_scripting::ffi::transform_2d::acacia_entity_set_position_2d);
    retain!(acacia_scripting::ffi::transform_2d::acacia_entity_get_global_transform_2d);
    retain!(acacia_scripting::ffi::transform_2d::acacia_entity_get_global_position_2d);
    retain!(acacia_scripting::ffi::camera_2d::acacia_camera2d_get);
    retain!(acacia_scripting::ffi::camera_2d::acacia_camera2d_set);
    retain!(acacia_scripting::ffi::camera_2d::acacia_camera2d_screen_to_world);
    retain!(acacia_scripting::ffi::camera_2d::acacia_camera2d_world_to_screen);

    retain!(acacia_scripting::ffi::window::acacia_window_get_width);
    retain!(acacia_scripting::ffi::window::acacia_window_get_height);
    retain!(acacia_scripting::ffi::window::acacia_window_set_size);
    retain!(acacia_scripting::ffi::window::acacia_window_get_title);
    retain!(acacia_scripting::ffi::window::acacia_window_set_title);
    retain!(acacia_scripting::ffi::window::acacia_window_get_scale_factor);
    retain!(acacia_scripting::ffi::window::acacia_window_is_focused);
    retain!(acacia_scripting::ffi::window::acacia_window_is_minimized);
    retain!(acacia_scripting::ffi::window::acacia_window_is_close_requested);
    retain!(acacia_scripting::ffi::window::acacia_window_is_resized_this_frame);
    retain!(acacia_scripting::ffi::window::acacia_window_get_mode);
    retain!(acacia_scripting::ffi::window::acacia_window_set_mode);
    retain!(acacia_scripting::ffi::window::acacia_window_is_resizable);
    retain!(acacia_scripting::ffi::window::acacia_window_set_resizable);
    retain!(acacia_scripting::ffi::window::acacia_window_is_vsync_enabled);
    retain!(acacia_scripting::ffi::window::acacia_window_set_vsync);
    retain!(acacia_scripting::ffi::window::acacia_window_is_cursor_visible);
    retain!(acacia_scripting::ffi::window::acacia_window_set_cursor_visible);
    retain!(acacia_scripting::ffi::window::acacia_window_get_cursor_lock_mode);
    retain!(acacia_scripting::ffi::window::acacia_window_set_cursor_lock_mode);
    retain!(acacia_scripting::ffi::window::acacia_window_request_close);

    retain!(acacia_scripting::ffi::node::acacia_node_create);
    retain!(acacia_scripting::ffi::node::acacia_node_is_node);
    retain!(acacia_scripting::ffi::node::acacia_node_get_id);
    retain!(acacia_scripting::ffi::node::acacia_node_clone);
    retain!(acacia_scripting::ffi::node::acacia_node_destroy);
    retain!(acacia_scripting::ffi::node::acacia_node_destroy_deferred);
    retain!(acacia_scripting::ffi::node::acacia_node_find_by_id);
    retain!(acacia_scripting::ffi::node::acacia_node_get_root_count);
    retain!(acacia_scripting::ffi::node::acacia_node_get_roots);
    retain!(acacia_scripting::ffi::node::acacia_node_find_by_group);
    // Group membership: `Node.AddToGroup` / `RemoveFromGroup` / `IsInGroup`
    // wrap these. Without retention the C# Node API throws at the first
    // group-tagging call from gameplay scripts.
    retain!(acacia_scripting::ffi::node::acacia_node_group_add);
    retain!(acacia_scripting::ffi::node::acacia_node_group_remove);
    retain!(acacia_scripting::ffi::node::acacia_node_group_contains);

    retain!(acacia_scripting::ffi::asset::acacia_asset_load);
    retain!(acacia_scripting::ffi::asset::acacia_asset_load_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_type_name_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_type_compatible_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_path_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_dependency_count_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_dependency_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_dependent_count_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_dependent_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_reload_ref);
    retain!(acacia_scripting::ffi::asset::acacia_asset_load_label);
    retain!(acacia_scripting::ffi::asset::acacia_handle_state);
    retain!(acacia_scripting::ffi::asset::acacia_handle_progress);
    retain!(acacia_scripting::ffi::asset::acacia_handle_error);
    retain!(acacia_scripting::ffi::asset::acacia_handle_release);
    retain!(acacia_scripting::ffi::asset::acacia_asset_preload);
    retain!(acacia_scripting::ffi::asset::acacia_asset_load_group);
    retain!(acacia_scripting::ffi::asset::acacia_asset_add_catalog);
    retain!(acacia_scripting::ffi::asset::acacia_asset_unload_label);
    retain!(acacia_scripting::ffi::asset::acacia_audio_clip_duration);
    retain!(acacia_scripting::ffi::asset::acacia_audio_clip_channels);
    retain!(acacia_scripting::ffi::asset::acacia_audio_clip_sample_rate);
    retain!(acacia_scripting::ffi::asset::acacia_audio_clip_load_type);

    retain!(acacia_scripting::ffi::input::acacia_input_keyboard_is_down);
    retain!(acacia_scripting::ffi::input::acacia_input_keyboard_is_held);
    retain!(acacia_scripting::ffi::input::acacia_input_keyboard_is_up);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_delta);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_is_down);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_is_held);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_is_up);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_position);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_scroll_delta);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_locked);
    retain!(acacia_scripting::ffi::input::acacia_input_mouse_visible);
    retain!(acacia_scripting::ffi::input::acacia_input_has_mouse);
    // Action-map lookup: `Input.ResolveAction(...).IsValid` calls
    // `acacia_input_find_action` and the three value-metadata helpers it
    // forwards to from `Input.FindActionCached`. Without these retained the
    // managed `[DllImport]` declarations resolve at runtime to nothing and
    // every action-based input script crashes with `EntryPointNotFoundException`.
    retain!(acacia_scripting::ffi::input::acacia_input_find_action);
    retain!(acacia_scripting::ffi::input::acacia_input_action_value_kind);
    retain!(acacia_scripting::ffi::input::acacia_input_action_value_type_id);
    retain!(acacia_scripting::ffi::input::acacia_input_action_value_schema_hash);
    // Action value reads + phase/edge queries: once an action resolves, the
    // managed `InputAction` API reads its value (`Value`, `TryReadVector2`,
    // ...) and lifecycle (`StartedThisFrame`, `IsActuated`, `Phase`, ...)
    // through these. Same retention requirement as `acacia_input_find_action`
    // above -- without them the first `InputAction.StartedThisFrame` etc. from
    // a gameplay script crashes with `EntryPointNotFoundException` because the
    // linker strips the otherwise-unreferenced symbols from the binary.
    retain!(acacia_scripting::ffi::input::acacia_input_is_pressed);
    retain!(acacia_scripting::ffi::input::acacia_input_was_pressed);
    retain!(acacia_scripting::ffi::input::acacia_input_was_released);
    retain!(acacia_scripting::ffi::input::acacia_input_was_performed);
    retain!(acacia_scripting::ffi::input::acacia_input_get_value);
    retain!(acacia_scripting::ffi::input::acacia_input_get_value_bool);
    retain!(acacia_scripting::ffi::input::acacia_input_get_value_vec2);
    retain!(acacia_scripting::ffi::input::acacia_input_get_value_tagged);
    retain!(acacia_scripting::ffi::input::acacia_input_get_value_custom);
    retain!(acacia_scripting::ffi::input::acacia_input_get_phase);
    retain!(acacia_scripting::ffi::input::acacia_input_was_performed_within);
    retain!(acacia_scripting::ffi::input::acacia_input_was_released_within);
    retain!(acacia_scripting::ffi::input::acacia_input_phase_duration);
    retain!(acacia_scripting::ffi::input::acacia_input_press_count);
    retain!(acacia_scripting::ffi::input::acacia_input_read_history);
    retain!(acacia_scripting::ffi::input::acacia_input_read_history_with_payloads);
    retain!(acacia_scripting::ffi::input::acacia_input_consume);
    retain!(acacia_scripting::ffi::input::acacia_input_read_control);
    retain!(acacia_scripting::ffi::input::acacia_input_read_control_custom);
    // Scheme / context / frame helpers on the `Input` static surface.
    retain!(acacia_scripting::ffi::input::acacia_input_active_scheme);
    retain!(acacia_scripting::ffi::input::acacia_input_set_scheme);
    retain!(acacia_scripting::ffi::input::acacia_input_push_context);
    retain!(acacia_scripting::ffi::input::acacia_input_get_frame_number);
    retain!(acacia_scripting::ffi::input::acacia_input_get_frame_timestamp);

    retain!(acacia_scripting::ffi::tween::acacia_tween_init);
    retain!(acacia_scripting::ffi::tween::acacia_tween_create_position);
    retain!(acacia_scripting::ffi::tween::acacia_tween_create_rotation);
    retain!(acacia_scripting::ffi::tween::acacia_tween_create_scale);
    retain!(acacia_scripting::ffi::tween::acacia_tween_create_uniform_scale);
    retain!(acacia_scripting::ffi::tween::acacia_tween_create_float);
    retain!(acacia_scripting::ffi::tween::acacia_tween_create_color);
    retain!(acacia_scripting::ffi::tween::acacia_tween_set_ease);
    retain!(acacia_scripting::ffi::tween::acacia_tween_set_delay);
    retain!(acacia_scripting::ffi::tween::acacia_tween_set_loops);
    retain!(acacia_scripting::ffi::tween::acacia_tween_set_from);
    retain!(acacia_scripting::ffi::tween::acacia_tween_pause);
    retain!(acacia_scripting::ffi::tween::acacia_tween_resume);
    retain!(acacia_scripting::ffi::tween::acacia_tween_kill);
    retain!(acacia_scripting::ffi::tween::acacia_tween_complete);
    retain!(acacia_scripting::ffi::tween::acacia_tween_is_active);
    retain!(acacia_scripting::ffi::tween::acacia_tween_set_on_complete);
    retain!(acacia_scripting::ffi::tween::acacia_tween_kill_all_for_entity);
    retain!(acacia_scripting::ffi::tween::acacia_tween_active_count);
    retain!(acacia_scripting::ffi::tween::acacia_tween_drain_completions);
    retain!(acacia_scripting::ffi::tween::acacia_tween_debug_list);

    retain!(acacia_scripting::ffi::physics_query::acacia_physics_get_gravity);
    retain!(acacia_scripting::ffi::physics_query::acacia_physics_set_gravity);

    retain!(acacia_scripting::ffi::audio::acacia_audio_play);
    retain!(acacia_scripting::ffi::audio::acacia_audio_play_at);
    retain!(acacia_scripting::ffi::audio::acacia_audio_play_at_2d);
    retain!(acacia_scripting::ffi::audio::acacia_audio_get_paused);
    retain!(acacia_scripting::ffi::audio::acacia_audio_set_paused);
    retain!(acacia_scripting::ffi::audio::acacia_audio_get_master_volume);
    retain!(acacia_scripting::ffi::audio::acacia_audio_set_master_volume);
    retain!(acacia_scripting::ffi::audio::acacia_audio_get_speed_of_sound);
    retain!(acacia_scripting::ffi::audio::acacia_audio_set_speed_of_sound);
    retain!(acacia_scripting::ffi::audio::acacia_audio_get_dsp_time);
    retain!(acacia_scripting::ffi::audio::acacia_audio_listener3d_get_volume);
    retain!(acacia_scripting::ffi::audio::acacia_audio_listener3d_set_volume);
    retain!(acacia_scripting::ffi::audio::acacia_audio_listener2d_get_volume);
    retain!(acacia_scripting::ffi::audio::acacia_audio_listener2d_set_volume);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_stop);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_pause);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_resume);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_set_volume);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_set_pitch);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_set_pan);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_is_finished);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_volume);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_pitch);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_pan);
    retain!(acacia_scripting::ffi::audio_voice::acacia_audio_voice_get_state);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_set_bus_volume);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_get_bus_volume);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_set_bus_muted);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_get_bus_muted);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_set_bus_paused);
    retain!(acacia_scripting::ffi::audio_mixer::acacia_audio_mixer_get_bus_paused);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_add);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_play);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_set_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_clear_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_has_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_pause_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_resume_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_stop_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_get);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source3d_set);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_add);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_play);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_set_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_clear_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_has_sound);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_pause_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_resume_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_stop_all);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_get);
    retain!(acacia_scripting::ffi::audio_source::acacia_audio_source2d_set);

    retain!(
        acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_set_blend_shape_weight
    );
    retain!(
        acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_get_blend_shape_weight
    );
    retain!(acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_clear_blend_shape_weights);
    retain!(
        acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_get_blend_shape_count
    );
    retain!(
        acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_get_blend_shape_name
    );
    retain!(acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_find_blend_shape);
    retain!(acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_set_blend_shape_weight_index);
    retain!(acacia_scripting::ffi::mesh_renderer::acacia_skinned_mesh_renderer_get_blend_shape_weight_index);

    // 2D sprite renderer + component probe FFI: without these, C#
    // `SpriteRenderer2D.Sprite = ...`, `SpriteRenderer2D.FlipX/FlipY = ...`,
    // and `Component.Get<T>()` throw `EntryPointNotFoundException` because
    // the linker strips the unreferenced symbols out of the shipped binary.
    // Same class of fix as the UI/node-group/input retentions above.
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_set_sprite);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_get_sprite);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_set_flip_x);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_set_flip_y);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_get_flip_x);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_get_flip_y);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_set_visible);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_get_visible);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_set_sorting_order);
    retain!(acacia_scripting::ffi::sprite_renderer::acacia_sprite_renderer2d_get_sorting_order);
    retain!(acacia_scripting::ffi::animator2d::acacia_animator2d_play);
    retain!(acacia_scripting::ffi::animator2d::acacia_animator2d_pause);
    retain!(acacia_scripting::ffi::animator2d::acacia_animator2d_resume);
    retain!(acacia_scripting::ffi::animator2d::acacia_animator2d_set_speed);
    retain!(acacia_scripting::ffi::animator2d::acacia_animator2d_just_finished);
    retain!(acacia_scripting::ffi::animator2d::acacia_animator2d_current_frame);
    retain!(acacia_scripting::ffi::component_probe::acacia_component_exists);
    retain!(acacia_scripting::ffi::component_probe::acacia_component_first);
    retain!(acacia_scripting::ffi::component_probe::acacia_component_count);
    retain!(acacia_scripting::ffi::component_probe::acacia_component_at);

    // 2D physics FFI — required for C# Rigidbody2D / Collider2D / queries to
    // resolve their P/Invoke entry points on macOS/Windows where the linker
    // strips unreferenced symbols from the executable.
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_get);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_set);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_apply_force);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_apply_impulse);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_apply_torque);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_apply_torque_impulse);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_get_linear_velocity);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_set_linear_velocity);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_get_angular_velocity);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_set_angular_velocity);
    retain!(acacia_scripting::ffi::rigidbody_2d::acacia_rigidbody2d_wake_up);
    retain!(acacia_physics2d::ffi::acacia_collider_2d_get_type);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_get_gravity);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_set_gravity);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_raycast);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_raycast_all);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_shapecast_circle);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_shapecast_box);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_overlap_circle);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_overlap_box);
    retain!(acacia_physics2d::ffi::acacia_physics_2d_point_inside);

    // UI FFI — backs `UI.Query`, `Element.*`, and `ElementStyle.*` on the
    // C# side. Without these, the first `UI.Query("#hp-fill")` from a HUD
    // script throws `EntryPointNotFoundException` because the linker
    // strips the unreferenced symbols out of the shipped binary.
    retain!(acacia_scripting::ffi::ui::acacia_ui_canvas_get);
    retain!(acacia_scripting::ffi::ui::acacia_ui_canvas_set);
    retain!(acacia_scripting::ffi::ui::acacia_ui_canvas_add);
    retain!(acacia_scripting::ffi::ui::acacia_ui_canvas_remove);
    retain!(acacia_scripting::ffi::ui::acacia_ui_query);
    retain!(acacia_scripting::ffi::ui::acacia_ui_query_on);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_get_text);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_set_text);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_set_attribute);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_get_attribute);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_set_style);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_get_style);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_add_class);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_remove_class);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_has_class);
    retain!(acacia_scripting::ffi::ui::acacia_ui_element_get_pseudo_state);
    retain!(acacia_scripting::ffi::ui::acacia_ui_events_read);
    retain!(acacia_scripting::ffi::ui::acacia_ui_free_string);

    // W7: retain `acacia-net` FFI symbols so production runtimes carry them
    // in `libacacia_runtime.so` alongside the dedicated `libacacia_net.so`
    // cdylib. The C# resolver in NativeLibraryResolver.cs tries the
    // standalone cdylib first; if it cannot be located, it falls back to
    // the main-program handle (the runtime binary), so retention here is
    // the production fallback path. See `crates/acacia-net/FFI_CONTRACT.md`.
    retain!(acacia_net::ffi::acacia_net_message_type_id_from_path);
    retain!(acacia_net::ffi::acacia_net_listen);
    retain!(acacia_net::ffi::acacia_net_connect);
    retain!(acacia_net::ffi::acacia_net_disconnect);
    retain!(acacia_net::ffi::acacia_net_connections);
    retain!(acacia_net::ffi::acacia_net_register_send);
    retain!(acacia_net::ffi::acacia_net_register_recv);
    retain!(acacia_net::ffi::acacia_net_send_bytes);
    retain!(acacia_net::ffi::acacia_net_broadcast_bytes);
    retain!(acacia_net::ffi::acacia_net_inbox_drain);
    retain!(acacia_net::ffi::acacia_net_inbox_len);
    retain!(acacia_net::ffi::acacia_net_drain_events);
    retain!(acacia_net::ffi::acacia_net_rpc_send);
}

fn add_platform_plugins(app: &mut App) {
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_mesh::MeshPlugin);
    app.add_plugin(acacia_image::ImagePlugin);
    app.add_plugin(acacia_input::InputPlugin);
    app.add_plugin(acacia_physics::PhysicsPlugin);
    app.add_plugin(acacia_animation::AnimationPlugin);
    app.add_plugin(acacia_scripting::ScriptingPlugin);
    app.add_plugin(acacia_tween::TweenPlugin::default());
    app.add_plugin(acacia_audio::AudioPlugin);
    // `TerrainPlugin` depends on `AssetServer` (from
    // `AssetLoaderPlugin`) and registers `Collider` defensively so it
    // can sit adjacent to `PhysicsPlugin` regardless of order. Render
    // wiring lives in a separate `TerrainRenderPlugin` that lands
    // with the render slice and runs after `RenderGraphPlugin`.
    app.add_plugin(acacia_terrain::TerrainPlugin);
    app.add_plugin(acacia_render::RenderGraphPlugin);
    app.add_plugin(acacia_gpu::GpuPlugin);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.add_plugin(acacia_material::PbrPlugin);
    // `TerrainRenderPlugin` follows `RenderGraphPlugin` (for the
    // `RenderPipeline` resource) and `GpuPlugin` (for `GpuDevice`).
    // It registers the GBuffer/shadow/debug render features and the
    // `EarlyUpdate` lazy GPU-pipeline init system.
    app.add_plugin(acacia_terrain::TerrainRenderPlugin);
    app.add_plugin(acacia_ui::UiPlugin);
    app.add_plugin(acacia_winit::WinitPlugin);
}

/// Register optional `PluginGroup`s that the project opts into via
/// `acacia.toml`'s `[plugins].groups`. Called between `add_platform_plugins`
/// and `boot_project` so component types, asset loaders, and node descriptors
/// for the requested groups are present before the startup scene loads.
///
/// Reads `runtime.toml` from the discovered data directory. Absent file or
/// empty list = native-3D defaults already provided by `add_platform_plugins`.
fn add_project_plugins(app: &mut App) {
    let Some(data_dir) = discover_data_dir() else {
        return;
    };
    let config = match RuntimeConfig::load(&data_dir) {
        Ok(c) => c,
        Err(err) => {
            tracing::warn!(
                "failed to read runtime.toml at {} while resolving plugin groups: {err}",
                data_dir.display()
            );
            return;
        }
    };

    apply_runtime_config(app, &config);
}

fn apply_runtime_config(app: &mut App, config: &RuntimeConfig) {
    for group in &config.plugins {
        match group.as_str() {
            "2D" => {
                tracing::info!("registering 2D plugin group");
                if let Some(angle) = config.isometric_angle {
                    tracing::info!("installing IsometricProjection({angle} deg) from acacia.toml");
                    app.add_resource(acacia_sprite::IsometricProjection::from_angle_degrees(
                        angle,
                    ));
                }
                app.add_plugin(acacia_sprite::SpritePlugin);
                app.add_plugin(acacia_physics2d::Physics2DPlugin);
                app.add_plugin(acacia_tilemap::TilemapPlugin);
                app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
                app.add_plugin(acacia_sprite::SpriteRenderPlugin);
                // Mirror the windowing layer's surface size into the sprite
                // `ScreenSize` resource so `prepare_sprite_view_uniform_system`
                // computes a non-degenerate ortho projection.
                app.add_exclusive_system(
                    acacia_ecs::Phase::EarlyUpdate,
                    sync_screen_size_from_window,
                );
            }
            "3D" => {
                // 3D components/material/physics are registered by
                // add_platform_plugins. Nothing additional to add.
            }
            other => {
                tracing::warn!("unknown plugin group '{other}' in runtime.toml; skipping");
            }
        }
    }
}

fn sync_screen_size_from_window(world: &mut acacia_ecs::World) {
    let Some(window) = world.get_resource::<acacia_window::WindowState>() else {
        return;
    };
    let width = window.width;
    let height = window.height;
    if width == 0 || height == 0 {
        return;
    }
    let needs_update = world
        .get_resource::<acacia_sprite::ScreenSize>()
        .map(|s| s.width != width || s.height != height)
        .unwrap_or(true);
    if needs_update {
        world.insert_resource(acacia_sprite::ScreenSize { width, height });
    }
}

fn boot_project(app: &mut App) {
    let Some(data_dir) = discover_data_dir() else {
        tracing::info!("acacia runtime data directory not found; starting default scene");
        ensure_visible_scene(app);
        return;
    };

    let config = match RuntimeConfig::load(&data_dir) {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(
                "failed to load runtime metadata from {}: {err}",
                data_dir.display()
            );
            RuntimeConfig::default()
        }
    };
    if !config.project_name.is_empty() {
        tracing::info!("starting Acacia project '{}'", config.project_name);
        if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
            window.title = config.project_name.clone();
        }
    }

    configure_persistence(app, &config);
    mount_asset_data(app, &data_dir);
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/ProjectSettings/*.acaciadata`. The CLI stages this directory
    // under `data/` so the action-map lookups (`Input.ResolveAction`) used by
    // gameplay scripts resolve against the project's authored bindings instead
    // of defaults. `load_all_settings` scans `<project_path>/ProjectSettings/`,
    // so the directory that *contains* `ProjectSettings/` is `data_dir`.
    acacia_app::load_all_settings(&mut app.world, &data_dir);
    load_managed_scripts(app, &data_dir);
    // Load native C-ABI plugin dylibs after the scripting host wired the
    // `PluginLibraryNotifier`, so each load notifies the C# DllImport resolver.
    load_native_plugins(app, &data_dir, &config.native_plugins);
    // RELEASE static linking: plugins force-linked into the host executable
    // have no dylib to load -- register them with the C# resolver under the
    // `@main` sentinel so `[DllImport("plugin")]` resolves to this process.
    register_static_native_plugins(app, &config.static_native_plugins);
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: must run after load_managed_scripts (DataBridge needs its
    // RegisterDataType calls) and before load_startup_node / script attach.
    acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    load_startup_node(app, &data_dir, &config);
    attach_pending_managed_scripts(app);
    ensure_visible_scene(app);
}

#[derive(Debug, serde::Deserialize)]
struct RuntimeConfig {
    #[serde(default)]
    project_name: String,
    #[serde(default)]
    startup_scene: Option<String>,
    #[serde(default)]
    startup_node_bin: Option<String>,
    /// Plugin group IDs the project opts into. Populated by the CLI from
    /// `acacia.toml`'s `[plugins].groups`. Each ID is dispatched in
    /// `add_project_plugins`; unknown IDs log a warning and are skipped.
    #[serde(default)]
    plugins: Vec<String>,
    /// Project-configured iso projection angle in degrees, sourced from
    /// `acacia.toml`'s `[rendering_2d].isometric_angle`. The runtime
    /// installs `IsometricProjection::from_angle_degrees(angle)` before
    /// `SpritePlugin` runs when the `"2D"` group is enabled.
    #[serde(default)]
    isometric_angle: Option<f32>,
    #[serde(default = "default_max_save_slots")]
    max_save_slots: u32,
    #[serde(default = "default_persistence_encryption")]
    persistence_encryption: String,
    #[serde(default = "default_persistence_integrity")]
    persistence_integrity: String,
    #[serde(default)]
    persistence_secret_key_env: Option<String>,
    /// RELEASE static-linked native plugin names. In release builds the CLI
    /// compiles each native plugin as a `staticlib` and force-links it into the
    /// host executable instead of shipping a dylib, so these have no path:
    /// they are registered with the C# DllImport resolver under the `@main`
    /// sentinel. Populated by the CLI from `acacia.toml`'s `[native_plugins]`
    /// on release builds; empty for dev builds.
    #[serde(default)]
    static_native_plugins: Vec<String>,
    /// Native C-ABI plugin dylibs to load at boot, keyed by manifest name.
    /// Each value is a data-dir-relative path to the compiled dylib. Populated
    /// by the CLI from `acacia.toml`'s `[native_plugins]`. Loaded (and watched
    /// for hot-reload) by `load_native_plugins`.
    #[serde(default)]
    native_plugins: std::collections::HashMap<String, String>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            project_name: String::new(),
            startup_scene: None,
            startup_node_bin: None,
            plugins: Vec::new(),
            isometric_angle: None,
            max_save_slots: default_max_save_slots(),
            persistence_encryption: default_persistence_encryption(),
            persistence_integrity: default_persistence_integrity(),
            persistence_secret_key_env: None,
            static_native_plugins: Vec::new(),
            native_plugins: std::collections::HashMap::new(),
        }
    }
}

impl RuntimeConfig {
    fn load(data_dir: &std::path::Path) -> Result<Self, RuntimeError> {
        let path = data_dir.join("runtime.toml");
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path)?;
        Ok(toml::from_str(&text)?)
    }
}

fn default_max_save_slots() -> u32 {
    10
}

fn default_persistence_encryption() -> String {
    "none".to_string()
}

fn default_persistence_integrity() -> String {
    "none".to_string()
}

fn configure_persistence(app: &mut App, config: &RuntimeConfig) {
    let app_name = if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    };

    let manager = match persistence_protection_from_config(config) {
        Ok(Some(protection)) => acacia_asset::PersistenceManager::desktop_with_protection(
            app_name,
            config.max_save_slots,
            protection,
        ),
        Ok(None) => acacia_asset::PersistenceManager::desktop(app_name, config.max_save_slots),
        Err(err) => {
            tracing::warn!("failed to configure persistence protection: {err}");
            return;
        }
    };

    match manager {
        Ok(manager) => app.world.insert_resource(manager),
        Err(err) => tracing::warn!("failed to configure persistence backend: {err}"),
    }
}

fn persistence_protection_from_config(
    config: &RuntimeConfig,
) -> Result<Option<acacia_asset::persistence::PersistenceProtection>, acacia_asset::PersistenceError>
{
    let encryption = config
        .persistence_encryption
        .parse::<acacia_asset::persistence::PersistenceEncryption>()?;
    let integrity = config
        .persistence_integrity
        .parse::<acacia_asset::persistence::PersistenceIntegrity>()?;
    if encryption == acacia_asset::persistence::PersistenceEncryption::None
        && integrity == acacia_asset::persistence::PersistenceIntegrity::None
    {
        return Ok(None);
    }

    acacia_asset::persistence::PersistenceProtection::from_env(
        encryption,
        integrity,
        config.persistence_secret_key_env.as_deref(),
    )
    .map(Some)
}

#[derive(Debug, thiserror::Error)]
enum RuntimeError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Asset(#[from] acacia_loader::AssetError),
    #[error("{0}")]
    Node(#[from] acacia_node::NodeError),
}

struct ManagedNativeRuntimeResource {
    _runtime: acacia_scripting::hosting::nativeaot::NativeAotRuntime,
}

impl acacia_ecs::Resource for ManagedNativeRuntimeResource {}

struct ManagedCoreClrRuntimeResource {
    _host: acacia_scripting::hosting::bridge::CoreClrHost,
}

impl acacia_ecs::Resource for ManagedCoreClrRuntimeResource {}

fn discover_data_dir() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("ACACIA_DATA_DIR").map(std::path::PathBuf::from) {
        if path.exists() {
            return Some(path);
        }
    }

    let exe = std::env::current_exe().ok();
    let mut candidates = Vec::new();
    if let Some(exe) = exe.as_ref() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("data"));
            if let Some(contents) = parent.parent() {
                candidates.push(contents.join("Resources/data"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("data"));
    }

    candidates.into_iter().find(|path| path.exists())
}

fn mount_asset_data(app: &mut App, data_dir: &std::path::Path) {
    let result = (|| -> Result<(), RuntimeError> {
        let server = app.world.resource_mut::<acacia_loader::AssetServer>();
        let catalog_path = data_dir.join("catalog.bin");
        if catalog_path.exists() {
            let bytes = std::fs::read(&catalog_path)?;
            let catalog = acacia_loader::BinaryCatalog::from_bytes(&bytes)?;
            server.add_catalog(catalog);
        }
        server.add_provider(acacia_loader::LocalProvider::new(data_dir));
        Ok(())
    })();

    if let Err(err) = result {
        tracing::warn!("failed to mount runtime asset data: {err}");
    }
}

fn load_managed_scripts(app: &mut App, data_dir: &std::path::Path) {
    let Some(scripts_dir) = data_dir.parent().map(|parent| parent.join("scripts")) else {
        return;
    };
    if !scripts_dir.exists() {
        return;
    }
    if load_native_scripts(app, &scripts_dir) {
        return;
    }
    load_coreclr_scripts(app, &scripts_dir);
}

fn load_native_scripts(app: &mut App, scripts_dir: &std::path::Path) -> bool {
    let Some(library) = first_native_script_library(&scripts_dir) else {
        return false;
    };

    let result = (|| -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
        let runtime = acacia_scripting::hosting::nativeaot::NativeAotRuntime::load(&library)?;
        let (dispatcher, data_dispatcher) = {
            let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
                &mut app.world as *mut acacia_ecs::World,
            ) else {
                return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
            };
            runtime.initialize()?
        };
        let play_dispatcher = runtime.play_dispatcher();
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);
        app.world.insert_resource(play_dispatcher);
        // Wire the managed plugin-library (un)register hooks into the app so
        // `load_dylib_plugin` can notify the C# DllImport resolver. The hook
        // types are byte-identical aliases of `acacia_app`'s, so they assign
        // without a cast. Only the NativeAOT host wires this; the CoreCLR path
        // is out of scope for this commit.
        let (register, unregister) = runtime.plugin_library_hooks();
        app.world
            .insert_resource(acacia_app::app::PluginLibraryNotifier {
                register,
                unregister,
            });
        app.world
            .insert_resource(ManagedNativeRuntimeResource { _runtime: runtime });
        Ok(())
    })();

    match result {
        Ok(()) => {
            tracing::info!("loaded NativeAOT scripts from {}", library.display());
            true
        }
        Err(err) => {
            tracing::error!("failed to load NativeAOT scripts: {err}");
            false
        }
    }
}

/// Load each configured native C-ABI plugin dylib from the data dir and, if a
/// file watcher could be created, start watching it for hot-reload.
///
/// Each `load_dylib_plugin` call notifies the scripting host's DllImport
/// resolver via the `PluginLibraryNotifier` resource installed by
/// `load_native_scripts`. A failed watcher does not block plugin loading; the
/// plugins are still loaded, just without hot-reload. The `DylibWatcher`
/// resource is only inserted when at least one watcher exists, which is what
/// makes `App::process_lib_reloads` live.
fn load_native_plugins(
    app: &mut App,
    data_dir: &std::path::Path,
    plugins: &std::collections::HashMap<String, String>,
) {
    if plugins.is_empty() {
        return;
    }

    let mut watcher = match acacia_dylib::LibWatcher::new() {
        Ok(watcher) => Some(watcher),
        Err(err) => {
            tracing::warn!(
                "failed to start native plugin watcher; loading without hot-reload: {err}"
            );
            None
        }
    };

    for (name, rel_path) in plugins {
        let path = data_dir.join(rel_path);
        match app.load_dylib_plugin(&path) {
            Ok(loaded) => {
                tracing::info!("loaded native plugin '{loaded}' from {}", path.display());
                if let Some(watcher) = watcher.as_mut() {
                    if let Err(err) = watcher.watch(&loaded, &path) {
                        tracing::warn!("failed to watch native plugin '{loaded}': {err}");
                    }
                }
            }
            Err(err) => {
                tracing::warn!(
                    "failed to load native plugin '{name}' from {}: {err}",
                    path.display()
                );
            }
        }
    }

    if let Some(watcher) = watcher {
        app.world
            .insert_resource(acacia_app::app::DylibWatcher(watcher));
    }
}

/// Register RELEASE static-linked native plugins with the scripting host.
///
/// Unlike `load_native_plugins`, there is nothing to `dlopen`: the plugin
/// archives were force-linked into the host executable by the CLI, so each
/// name is registered under the `@main` sentinel and resolved out of the host
/// process by the C# DllImport resolver.
fn register_static_native_plugins(app: &App, names: &[String]) {
    for name in names {
        app.register_static_native_plugin(name);
        tracing::info!("registered static native plugin '{name}'");
    }
}

fn load_coreclr_scripts(app: &mut App, scripts_dir: &std::path::Path) {
    let Some(runtime_config) = first_coreclr_runtime_config(scripts_dir) else {
        return;
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        tracing::error!(
            "failed to determine CoreCLR assembly name from {}",
            runtime_config.display()
        );
        return;
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));

    let result = (|| -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
        let host = acacia_scripting::hosting::bridge::CoreClrHost::init(&runtime_config)?;
        {
            let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
                &mut app.world as *mut acacia_ecs::World,
            ) else {
                return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
            };
            host.initialize_project_assembly(&assembly)?;
        }
        let (dispatcher, data_dispatcher, play_dispatcher) =
            host.resolve_project_dispatchers(&assembly, &assembly_stem)?;
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);
        app.world.insert_resource(play_dispatcher);
        app.world
            .insert_resource(ManagedCoreClrRuntimeResource { _host: host });
        Ok(())
    })();

    match result {
        Ok(()) => tracing::info!("loaded CoreCLR scripts from {}", assembly.display()),
        Err(err) => tracing::error!("failed to load CoreCLR scripts: {err}"),
    }
}

fn first_native_script_library(scripts_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let extension = native_script_extension();
    let mut files = collect_files(scripts_dir).ok()?;
    files.sort();
    files.into_iter().find(|path| {
        path.extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value == extension)
    })
}

fn first_coreclr_runtime_config(scripts_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut files = collect_files(scripts_dir).ok()?;
    files.sort();
    files.into_iter().find(|path| {
        path.file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.ends_with(".runtimeconfig.json"))
    })
}

fn coreclr_runtime_config_stem(path: &std::path::Path) -> Option<String> {
    path.file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_suffix(".runtimeconfig.json"))
        .map(str::to_string)
}

#[cfg(target_os = "macos")]
fn native_script_extension() -> &'static str {
    "dylib"
}

#[cfg(target_os = "linux")]
fn native_script_extension() -> &'static str {
    "so"
}

#[cfg(target_os = "windows")]
fn native_script_extension() -> &'static str {
    "dll"
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn native_script_extension() -> &'static str {
    "so"
}

fn load_startup_node(app: &mut App, data_dir: &std::path::Path, config: &RuntimeConfig) {
    let Some(node_path) = config
        .startup_node_bin
        .as_deref()
        .map(|path| data_dir.join(path))
    else {
        tracing::info!("no startup node configured; starting default scene");
        return;
    };

    if !node_path.exists() {
        tracing::warn!("startup node {} does not exist", node_path.display());
        return;
    }

    let result = (|| -> Result<(), RuntimeError> {
        let bytes = std::fs::read(&node_path)?;
        // ACND v1 binary cannot represent `[node.transform_2d]` (per
        // `acacia_node::binary::write_binary`). The CLI's `step_pack_nodes`
        // falls back to writing the source TOML into the `.bin` slot when
        // binary serialization fails. Detect that here and parse as TOML.
        let node_file = match acacia_node::binary::read_binary(&bytes) {
            Ok(nf) => nf,
            Err(_) => {
                let s = std::str::from_utf8(&bytes).map_err(|e| {
                    RuntimeError::Node(acacia_node::NodeError::BinaryDe(format!(
                        "startup node is neither ACND binary nor UTF-8 TOML: {e}"
                    )))
                })?;
                toml::from_str::<acacia_node::NodeFile>(s).map_err(|e| {
                    RuntimeError::Node(acacia_node::NodeError::BinaryDe(format!(
                        "startup node TOML fallback parse failed: {e}"
                    )))
                })?
            }
        };
        let node_id = node_file.header.id;
        if app
            .world
            .resource::<acacia_node::LoadedNodeRegistry>()
            .is_loaded(node_id)
        {
            return Err(RuntimeError::Node(acacia_node::NodeError::DuplicateNodeId(
                node_id,
            )));
        }

        let load = acacia_node::load_node_file_into_world(&mut app.world, &node_file)?;
        app.world
            .register_component::<acacia_node::LoadedNodeOwner>("LoadedNodeOwner");
        for &entity in &load.all_entities {
            app.world
                .add_component(entity, acacia_node::LoadedNodeOwner(load.node_id));
        }
        app.world
            .resource_mut::<acacia_node::LoadedNodeRegistry>()
            .register_node(acacia_node::LoadedNode {
                node_id: load.node_id,
                name: load.node_name,
                path: node_path.display().to_string(),
                root_entities: load.root_entities,
            });
        Ok(())
    })();

    match result {
        Ok(()) => tracing::info!(
            "loaded startup node {}{}",
            node_path.display(),
            config
                .startup_scene
                .as_deref()
                .map(|scene| format!(" from {scene}"))
                .unwrap_or_default()
        ),
        Err(err) => tracing::error!("failed to load startup node {}: {err}", node_path.display()),
    }
}

#[derive(Debug)]
struct PendingManagedScriptEntry {
    entity_bits: u64,
    script_name: String,
    field_toml: Vec<u8>,
}

fn attach_pending_managed_scripts(app: &mut App) {
    let Some(play) = app
        .world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .copied()
    else {
        return;
    };

    let entries = collect_pending_managed_script_entries(&app.world);
    if entries.is_empty() {
        return;
    }

    let buffer = encode_pending_managed_script_entries(&entries);
    if buffer.len() > i32::MAX as usize {
        tracing::error!(
            "managed script attach buffer is too large: {} bytes",
            buffer.len()
        );
        return;
    }

    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len: i32 = 0;
    let mut attached = 0usize;
    let mut failed = 0usize;
    {
        let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
            &mut app.world as *mut acacia_ecs::World,
        ) else {
            tracing::error!("failed to enter world pointer while attaching managed scripts");
            unsafe { (play.free)(out_ptr) };
            return;
        };

        let created = unsafe {
            (play.enter)(
                buffer.as_ptr(),
                buffer.len() as i32,
                &mut out_ptr,
                &mut out_len,
            )
        };
        if created < 0 {
            tracing::error!("managed play enter failed while attaching node scripts");
            if !out_ptr.is_null() {
                unsafe { (play.free)(out_ptr) };
            }
            return;
        }
        if out_ptr.is_null() || out_len <= 0 {
            tracing::warn!(
                "managed play enter created no scripts from {} authored entries",
                entries.len()
            );
            if !out_ptr.is_null() {
                unsafe { (play.free)(out_ptr) };
            }
            return;
        }

        let response =
            unsafe { std::slice::from_raw_parts(out_ptr as *const u8, out_len as usize) };
        for chunk in response.chunks_exact(32) {
            let entity_bits = u64::from_le_bytes(chunk[0..8].try_into().unwrap());
            let type_id = u64::from_le_bytes(chunk[8..16].try_into().unwrap());
            let gc_handle = u64::from_le_bytes(chunk[16..24].try_into().unwrap());
            let status = acacia_scripting::ffi::script::acacia_script_attach(
                acacia_scripting::types::FfiEntity(entity_bits),
                acacia_scripting::types::FfiScriptTypeId(type_id),
                acacia_scripting::types::FfiGCHandle(gc_handle),
            );
            if status == acacia_scripting::StatusCode::Ok {
                attached += 1;
            } else {
                failed += 1;
                tracing::warn!(
                    "failed to attach managed script entity={entity_bits:#x} type={type_id:#x}: {:?}",
                    status
                );
            }
        }
    }
    unsafe { (play.free)(out_ptr) };

    if failed == 0 {
        tracing::info!(
            "attached {attached}/{} managed scripts from node data",
            entries.len()
        );
    } else {
        tracing::warn!(
            "attached {attached}/{} managed scripts from node data ({failed} failed)",
            entries.len()
        );
    }
}

fn collect_pending_managed_script_entries(
    world: &acacia_ecs::World,
) -> Vec<PendingManagedScriptEntry> {
    let type_id = acacia_core::ComponentTypeId::of::<acacia_ecs::PendingScriptFields>();
    let mut entries = Vec::new();

    for (entity, ptr) in world.iter_component_by_id(type_id) {
        let pending = unsafe { &*(ptr as *const acacia_ecs::PendingScriptFields) };
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        for (script_name, field_toml) in &pending.scripts {
            entries.push(PendingManagedScriptEntry {
                entity_bits,
                script_name: script_name.clone(),
                field_toml: field_toml.clone(),
            });
        }
    }

    entries.sort_by(|a, b| {
        a.entity_bits
            .cmp(&b.entity_bits)
            .then_with(|| a.script_name.cmp(&b.script_name))
    });
    entries
}

fn encode_pending_managed_script_entries(entries: &[PendingManagedScriptEntry]) -> Vec<u8> {
    let mut buffer = Vec::new();
    for entry in entries {
        let name_bytes = entry.script_name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            tracing::warn!(
                "skipping managed script with overlong type name: {}",
                entry.script_name
            );
            continue;
        }
        if entry.field_toml.len() > u32::MAX as usize {
            tracing::warn!(
                "skipping managed script {} because field data is too large",
                entry.script_name
            );
            continue;
        }

        buffer.extend_from_slice(&entry.entity_bits.to_le_bytes());
        buffer.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buffer.extend_from_slice(name_bytes);
        buffer.extend_from_slice(&(entry.field_toml.len() as u32).to_le_bytes());
        buffer.extend_from_slice(&entry.field_toml);
    }
    buffer
}

fn ensure_visible_scene(app: &mut App) {
    let has_camera = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_render::Camera3D>(entity)
            .is_some()
    });
    let has_camera_2d = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_sprite::Camera2D>(entity)
            .is_some()
    });
    let has_mesh = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_render::MeshRenderer>(entity)
            .is_some()
    });
    let has_ui = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_ui::UICanvas>(entity)
            .is_some()
    });
    let has_sprite = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_sprite::SpriteRenderer2D>(entity)
            .is_some()
    });
    let has_tilemap = app.world.all_entities().any(|entity| {
        app.world
            .get_component::<acacia_tilemap::Tilemap>(entity)
            .is_some()
    });

    // 2D scenes own their own camera + renderer set (`Camera2D` +
    // `SpriteRenderer2D`/`Tilemap`). Don't spawn the 3D default camera or cube
    // over them — that would composite a blue placeholder on top of the
    // intended 2D output.
    let scene_has_2d = has_camera_2d || has_sprite || has_tilemap;

    if !has_camera && !scene_has_2d {
        spawn_default_camera(app);
    }
    if !has_mesh && !has_ui && !scene_has_2d {
        spawn_default_cube(app);
    }
}

fn spawn_default_camera(app: &mut App) {
    let entity = acacia_node::create_node(&mut app.world);
    let transform = acacia_ecs::GlobalTransform3D {
        position: glam::Vec3::new(0.0, 0.0, 4.0),
        rotation: glam::Quat::IDENTITY,
        scale: glam::Vec3::ONE,
    };
    app.world.add_component(
        entity,
        acacia_ecs::LocalTransform3D {
            position: transform.position,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
    app.world.add_component(entity, transform);
    let mut camera = acacia_render::Camera3D::default();
    camera.clear_mode = acacia_render::CameraClearMode::SolidColor;
    camera.clear_color = [0.035, 0.04, 0.055, 1.0];
    app.world.add_component(entity, camera);
}

fn spawn_default_cube(app: &mut App) {
    let mesh_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(
        0xacac_1a00_0000_0000_0000_000000000001,
    ));
    let material_id = acacia_render::MaterialId(acacia_core::AssetId::from_uuid(
        uuid::Uuid::from_u128(0xacac_1a00_0000_0000_0000_000000000002),
    ));

    let mesh = acacia_loader::Handle::<acacia_mesh::Mesh>::new(mesh_id);
    mesh.set_loading();
    mesh.set_loaded(acacia_mesh::cube_mesh());

    if let Some(materials) = app
        .world
        .get_resource_mut::<acacia_material::MaterialStore>()
    {
        if !materials.contains(material_id) {
            materials.insert(
                material_id,
                acacia_material::UnlitMaterial {
                    base_color: [0.2, 0.65, 1.0, 1.0],
                    ..Default::default()
                },
            );
        }
    }

    let entity = acacia_node::create_node(&mut app.world);
    app.world.add_component(
        entity,
        acacia_render::MeshFilter {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        acacia_render::MeshRenderer {
            material: material_id,
            enabled: true,
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: false,
        },
    );
}

fn collect_files(dir: &std::path::Path) -> Result<Vec<std::path::PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    Ok(files)
}

fn collect_files_inner(
    dir: &std::path::Path,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

pub fn run_native() -> Result<(), acacia_winit::WinitError> {
    init_logging();
    acacia_winit::run_winit(build_app())
}

#[no_mangle]
pub extern "C" fn acacia_runtime_entry() {
    init_logging();
    let mut app = build_app();
    app.run_once();
}

#[cfg(not(target_os = "android"))]
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() {
    init_logging();
    if let Err(err) = acacia_winit::run_winit(build_app()) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(android_app: acacia_winit::AndroidApp) {
    init_logging();
    if let Err(err) = acacia_winit::run_android(build_app(), android_app) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_scene_has_camera_and_renderable() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_plugin(acacia_render::RenderGraphPlugin);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_ui::UiPlugin);
        ensure_visible_scene(&mut app);

        assert!(app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::Camera3D>(entity)
                .is_some()
        }));
        assert!(app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::MeshRenderer>(entity)
                .is_some()
        }));
    }

    #[test]
    fn isometric_angle_from_config_is_installed_before_sprite_plugin() {
        let config = RuntimeConfig {
            plugins: vec!["2D".to_string()],
            isometric_angle: Some(30.0),
            ..RuntimeConfig::default()
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        apply_runtime_config(&mut app, &config);

        let proj = app
            .world
            .get_resource::<acacia_sprite::IsometricProjection>()
            .expect("IsometricProjection resource should be present");
        let expected_cos = 30_f32.to_radians().cos();
        let expected_sin = 30_f32.to_radians().sin();
        assert!(
            (proj.axis.x - expected_cos).abs() < 1e-6,
            "axis.x mismatch: {} vs {expected_cos}",
            proj.axis.x
        );
        assert!(
            (proj.axis.y - expected_sin).abs() < 1e-6,
            "axis.y mismatch: {} vs {expected_sin}",
            proj.axis.y
        );
    }

    #[test]
    fn runtime_2d_group_draws_tilemaps_before_sprites() {
        let config = RuntimeConfig {
            plugins: vec!["2D".to_string()],
            ..RuntimeConfig::default()
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_resource(acacia_render::RenderPipeline::new());
        apply_runtime_config(&mut app, &config);

        let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
        let features: Vec<&'static str> =
            pipeline.feature_info().iter().map(|info| info.id).collect();
        let tilemap = features
            .iter()
            .position(|id| *id == "acacia::tilemap")
            .expect("runtime 2D group should register tilemap rendering");
        let sprite = features
            .iter()
            .position(|id| *id == "acacia::sprite")
            .expect("runtime 2D group should register sprite rendering");

        assert!(
            tilemap < sprite,
            "runtime 2D group must render tilemaps before sprites; features: {features:?}"
        );
    }

    #[test]
    fn persistence_protection_defaults_to_disabled() {
        let config = RuntimeConfig::default();
        let protection = persistence_protection_from_config(&config).unwrap();
        assert!(protection.is_none());
    }

    #[test]
    fn persistence_protection_requires_configured_secret() {
        let config = RuntimeConfig {
            persistence_encryption: "aes-256-gcm".to_string(),
            persistence_integrity: "hmac-sha256".to_string(),
            persistence_secret_key_env: Some("ACACIA_TEST_MISSING_SAVE_KEY".to_string()),
            ..RuntimeConfig::default()
        };

        let err = persistence_protection_from_config(&config).unwrap_err();
        assert!(err.to_string().contains("is not set"));
    }

    #[test]
    fn persistence_protection_accepts_env_secret() {
        std::env::set_var("ACACIA_TEST_PRESENT_SAVE_KEY", "test-secret");
        let config = RuntimeConfig {
            persistence_encryption: "aes_256_gcm".to_string(),
            persistence_integrity: "hmac_sha256".to_string(),
            persistence_secret_key_env: Some("ACACIA_TEST_PRESENT_SAVE_KEY".to_string()),
            ..RuntimeConfig::default()
        };

        let protection = persistence_protection_from_config(&config).unwrap();
        assert!(protection.is_some());
        std::env::remove_var("ACACIA_TEST_PRESENT_SAVE_KEY");
    }

    #[test]
    fn native_plugins_table_parses_into_map() {
        let toml = "[native_plugins]\nfoo = \"plugins/libfoo.dylib\"\n";
        let config: RuntimeConfig = toml::from_str(toml).expect("config should parse");
        assert_eq!(
            config.native_plugins.get("foo").map(String::as_str),
            Some("plugins/libfoo.dylib")
        );
    }

    // Builds the sibling acacia-dylib `test-plugin` fixture (manifest name
    // `test_plugin`, exports `add`/`get_value`) and returns its compiled dylib
    // path. Mirrors crates/acacia-dylib/tests/phase_gate.rs:5-27.
    fn build_fixture() -> std::path::PathBuf {
        let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../acacia-dylib/tests/fixtures/test-plugin");

        let cargo = env!("CARGO");
        let output = std::process::Command::new(cargo)
            .arg("build")
            .current_dir(&fixture_dir)
            .output()
            .expect("failed to run cargo build");

        assert!(
            output.status.success(),
            "cargo build failed for test-plugin fixture:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );

        acacia_dylib::dylib_output_path(&fixture_dir, "test-plugin", "debug")
    }

    static PLUGIN_REGISTER_LOG: std::sync::Mutex<Vec<(String, String)>> =
        std::sync::Mutex::new(Vec::new());

    // SAFETY: caller passes valid UTF-8 byte slices whose pointers live for the
    // duration of the call (matches the real notifier contract).
    unsafe extern "C" fn mock_register(
        name_ptr: *const u8,
        name_len: i32,
        path_ptr: *const u8,
        path_len: i32,
    ) {
        let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize))
            .unwrap()
            .to_string();
        let path = std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len as usize))
            .unwrap()
            .to_string();
        PLUGIN_REGISTER_LOG.lock().unwrap().push((name, path));
    }

    #[test]
    fn load_native_plugins_loads_and_notifies() {
        let built = build_fixture();
        let filename = acacia_dylib::dylib_filename("test-plugin");

        let data_dir = tempfile::tempdir().expect("tempdir should be created");
        let plugins_dir = data_dir.path().join("plugins");
        std::fs::create_dir_all(&plugins_dir).expect("plugins dir should be created");
        std::fs::copy(&built, plugins_dir.join(&filename)).expect("dylib copy should succeed");

        let rel_path = format!("plugins/{filename}");
        let mut map = std::collections::HashMap::new();
        map.insert("test_plugin".to_string(), rel_path);

        PLUGIN_REGISTER_LOG.lock().unwrap().clear();
        let mut app = App::new();
        app.world
            .insert_resource(acacia_app::app::PluginLibraryNotifier {
                register: Some(mock_register),
                unregister: None,
            });

        load_native_plugins(&mut app, data_dir.path(), &map);

        assert!(
            app.world
                .get_resource::<acacia_app::app::DylibRegistry>()
                .expect("DylibRegistry should exist after loading")
                .is_loaded("test_plugin"),
            "test_plugin should be loaded in the registry"
        );

        let log = PLUGIN_REGISTER_LOG.lock().unwrap();
        assert_eq!(log.len(), 1, "exactly one plugin should be registered");
        assert_eq!(log[0].0, "test_plugin");
        assert!(
            log[0].1.ends_with(&filename),
            "registered path should end with the dylib filename, got {:?}",
            log[0].1
        );
        assert!(
            std::path::Path::new(&log[0].1).is_absolute(),
            "registered path should be absolute, got {:?}",
            log[0].1
        );
    }
}
