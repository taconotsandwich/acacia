use super::*;
use acacia_core::AssetId;

#[test]
fn installing_twice_keeps_one_effective_sprite_override() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_plugin(AnimationPlugin2D);

    let registry = app.world.resource::<EffectiveSpriteRegistry>();
    assert!(registry.contains(SPRITE_ANIMATOR_OVERRIDE_ID));
    assert_eq!(registry.iter().count(), 1);
}

/// An entity whose animator sits on the second of two frames, and that
/// frame's asset id.
fn spawn_animator_on_second_frame(app: &mut App) -> (Entity, AssetId) {
    use crate::clip::SpriteAnimationClip;
    use acacia_animation_core::PlaybackDirection;

    let frames: Vec<Handle<Sprite>> = (0..2).map(|_| Handle::<Sprite>::new(AssetId::new())).collect();
    let second = frames[1].id();
    let clip = Handle::<SpriteAnimationClip>::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&clip));
    assert!(acacia_loader::engine::handle_set_loaded(
        &clip,
        SpriteAnimationClip {
            frames,
            frame_offsets: vec![0.0, 0.25, 0.5],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        }
    ));

    let entity = app.world.spawn();
    let mut animator = SpriteAnimator::new(clip);
    animator.seek(0.30).unwrap();
    app.world.add_component(entity, animator);
    (entity, second)
}

#[test]
fn override_resolves_the_animators_current_frame() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    let (entity, second) = spawn_animator_on_second_frame(&mut app);

    assert_eq!(
        sprite_animator_effective_sprite(&app.world, entity).map(|handle| handle.id()),
        Some(second)
    );
    let bare = app.world.spawn();
    assert!(sprite_animator_effective_sprite(&app.world, bare).is_none());
}

#[test]
fn override_declines_for_a_disabled_or_inactive_animator() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    let (entity, _) = spawn_animator_on_second_frame(&mut app);

    app.world.set_component_enabled::<SpriteAnimator>(entity, false);
    assert!(sprite_animator_effective_sprite(&app.world, entity).is_none());

    app.world.set_component_enabled::<SpriteAnimator>(entity, true);
    app.world.set_active(entity, false);
    assert!(sprite_animator_effective_sprite(&app.world, entity).is_none());
}
