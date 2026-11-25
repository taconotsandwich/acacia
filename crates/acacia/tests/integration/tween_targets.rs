/// Compile through the game facade: direct acacia-tween tests cannot detect a
/// missing package feature forwarding edge.
#[test]
fn subsystem_packages_expose_their_tween_targets() {
    use acacia::tweening::{TweenColor, TweenTarget};
    TweenTarget::<f32>::named("target").unwrap();
    #[cfg(feature = "acacia-audio")]
    {
        let _ = TweenTarget::audio_volume;
        let _ = TweenTarget::audio_pitch;
    }
    #[cfg(feature = "acacia-rendering2d")]
    let _ = TweenTarget::camera_orthographic_size;
    #[cfg(feature = "acacia-rendering3d")]
    {
        let _ = TweenTarget::camera_field_of_view;
        let _ = TweenTarget::material_float;
        let _ = TweenTarget::<TweenColor>::material_color;
    }
    #[cfg(feature = "acacia-ui")]
    {
        let _ = TweenTarget::ui_float;
        let _ = TweenTarget::ui_vector2;
        let _ = TweenTarget::<TweenColor>::ui_color;
    }
}
