use super::*;

#[test]
fn installing_twice_keeps_one_effective_sprite_override() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_plugin(AnimationPlugin2D);

    let registry = app.world.resource::<EffectiveSpriteRegistry>();
    assert!(registry.contains(ANIMATOR2D_OVERRIDE_ID));
    assert_eq!(registry.iter().count(), 1);
}

#[test]
fn override_resolves_the_animators_current_frame() {
    use crate::clip::{AnimationClip2D, PlaybackDirection};
    use acacia_core::AssetId;

    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);

    let frames: Vec<Handle<Sprite>> = (0..2)
        .map(|_| Handle::<Sprite>::new(AssetId::new()))
        .collect();
    let second = frames[1].id();
    let clip = Handle::<AnimationClip2D>::new(AssetId::new());
    assert!(clip.set_loading());
    assert!(clip.set_loaded(AnimationClip2D {
        frames,
        frame_offsets: vec![0.0, 0.25, 0.5],
        repeat_count: 0,
        direction: PlaybackDirection::Forward,
    }));

    let entity = app.world.spawn();
    let mut animator = Animator2D::new(clip);
    animator.seek(0.30);
    app.world.add_component(entity, animator);

    assert_eq!(
        animator2d_effective_sprite(&app.world, entity).map(|handle| handle.id()),
        Some(second)
    );
    let bare = app.world.spawn();
    assert!(animator2d_effective_sprite(&app.world, bare).is_none());
}
