use super::*;

#[test]
fn pbr_lighting_is_shadowed_where_the_shadow_maps_fit() {
    // Forward PBR samples ten material textures: with the four shadow maps,
    // the environment cube, shared BRDF/LTC lookup, ambient occlusion,
    // contact mask and cloud transmission that is nineteen (twenty with cookies).
    assert_eq!(
        LightingVariant::choose(true, 18, 10, false, false),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 19, 10, false, false),
        LightingVariant::Shadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 6, false, false),
        LightingVariant::Shadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 18, 10, false, true),
        LightingVariant::UnshadowedCookies
    );
    assert_eq!(
        LightingVariant::choose(true, 19, 10, false, true),
        LightingVariant::Shadowed
    );
    assert_eq!(
        LightingVariant::choose(true, 20, 10, false, true),
        LightingVariant::ShadowedCookies
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 6, false, true),
        LightingVariant::ShadowedCookies
    );
}

#[test]
fn texture_budget_drop_order_for_16_and_32_keeps_shadows_with_cookies() {
    // Without cookies: 16 sampled textures preserve SSR exactly as before.
    assert_eq!(
        LightingVariant::choose(true, 16, 6, true, false),
        LightingVariant::ShadowedReflections
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 10, true, false),
        LightingVariant::UnshadowedReflections
    );
    assert_eq!(
        LightingVariant::choose(true, 16, 4, false, false),
        LightingVariant::Shadowed
    );

    // With cookies active at 16 sampled textures: drop order is SSR -> cookies -> shadows.
    // - Deferred (other=6, SSR requested): keeps shadows + cookies (16), drops SSR.
    assert_eq!(
        LightingVariant::choose(true, 16, 6, true, true),
        LightingVariant::ShadowedCookies
    );
    // - Tighter stage (other=7, SSR requested): keeps shadows (16), drops SSR then cookies.
    assert_eq!(
        LightingVariant::choose(true, 16, 7, true, true),
        LightingVariant::Shadowed
    );
    // - Terrain forward (other=4): keeps shadows + cookies (14).
    assert_eq!(
        LightingVariant::choose(true, 16, 4, false, true),
        LightingVariant::ShadowedCookies
    );
    // - Forward opaque (other=10, SSR requested): shadows don't fit (19 > 16), keeps cookies (16), drops SSR.
    assert_eq!(
        LightingVariant::choose(true, 16, 10, true, true),
        LightingVariant::UnshadowedCookies
    );
    // - Transmissive (other=11): drops shadows, cookies, and SSR to stay within 16.
    assert_eq!(
        LightingVariant::choose(true, 16, 11, false, true),
        LightingVariant::Unshadowed
    );

    // 32 sampled textures: shadows + cookies + SSR all fit across every pass.
    assert_eq!(
        LightingVariant::choose(true, 32, 6, true, true),
        LightingVariant::ShadowedCookiesReflections
    );
    assert_eq!(
        LightingVariant::choose(true, 32, 7, true, true),
        LightingVariant::ShadowedCookiesReflections
    );
    assert_eq!(
        LightingVariant::choose(true, 32, 10, true, true),
        LightingVariant::ShadowedCookiesReflections
    );
    assert_eq!(
        LightingVariant::choose(true, 32, 10, false, true),
        LightingVariant::ShadowedCookies
    );
    assert_eq!(
        LightingVariant::choose(true, 32, 11, false, true),
        LightingVariant::ShadowedCookies
    );
}

#[test]
fn pbr_lighting_is_unshadowed_without_shadow_map_support() {
    assert_eq!(
        LightingVariant::choose(false, 128, 0, false, false),
        LightingVariant::Unshadowed
    );
    assert_eq!(
        LightingVariant::choose(false, 128, 0, false, true),
        LightingVariant::UnshadowedCookies
    );
    assert_eq!(
        LightingVariant::choose(false, 16, 11, false, true),
        LightingVariant::Unshadowed
    );
}

#[test]
fn each_variant_declares_its_bindings() {
    let bindings = |variant| {
        layout_entries(variant)
            .iter()
            .map(|entry| entry.binding)
            .collect::<Vec<_>>()
    };
    assert_eq!(bindings(LightingVariant::Lights), [0, 1, 2, 15, 20]);
    assert_eq!(
        bindings(LightingVariant::Unshadowed),
        [0, 1, 2, 10, 11, 12, 13, 14, 16, 17, 18, 19, 23, 15, 20, 22, 25]
    );
    assert_eq!(
        bindings(LightingVariant::Shadowed),
        (0..=2)
            .chain(4..=14)
            .chain([16, 17, 18, 19, 23, 15, 20, 21, 22, 25])
            .collect::<Vec<_>>()
    );
}

#[test]
fn fragment_layout_image_counts_match_the_variant_budget() {
    for (variant, expected) in [
        (LightingVariant::Lights, 0),
        (LightingVariant::Unshadowed, 5),
        (LightingVariant::UnshadowedReflections, 6),
        (LightingVariant::UnshadowedCookies, 6),
        (LightingVariant::UnshadowedCookiesReflections, 7),
        (LightingVariant::Shadowed, 9),
        (LightingVariant::ShadowedReflections, 10),
        (LightingVariant::ShadowedCookies, 10),
        (LightingVariant::ShadowedCookiesReflections, 11),
    ] {
        let entries = layout_entries(variant);
        assert!(
            entries
                .iter()
                .all(|entry| entry.visibility == acacia_rhi::ShaderStages::FRAGMENT)
        );
        let images = entries
            .iter()
            .filter(|entry| matches!(entry.ty, acacia_rhi::BindingType::Texture { .. }))
            .count();
        assert_eq!(images, expected, "{variant:?}");
        use acacia_rhi::{BindingType, BufferBindingType};
        let storage = entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.ty,
                    BindingType::Buffer {
                        ty: BufferBindingType::Storage { .. },
                        ..
                    }
                )
            })
            .count();
        let uniform = entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.ty,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(storage, if variant == LightingVariant::Lights { 2 } else { 3 });
        assert_eq!(
            uniform,
            if variant == LightingVariant::Lights {
                3
            } else {
                7 + usize::from(variant.shadowed()) + usize::from(variant.cookies())
            }
        );
        assert!(entries.iter().any(|entry| entry.binding == 1
            && matches!(
                entry.ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                }
            )));
        println!(
            "LI33 actual LightingLayouts {variant:?}: fragment images={images}, storage={storage}, uniform={uniform}"
        );
    }
}

#[test]
fn thin_profiles_use_one_uniform_without_an_image_or_storage_binding() {
    use acacia_rhi::{BindingType, BufferBindingType, ShaderStages};
    assert_eq!(
        std::mem::size_of::<[crate::GpuDiffusionProfile; crate::DIFFUSION_PROFILE_SLOTS]>(),
        768
    );
    for (variant, uniforms, images, samplers) in [
        (LightingVariant::Lights, 3, 0, 0),
        (LightingVariant::Unshadowed, 7, 5, 2),
        (LightingVariant::Shadowed, 8, 9, 4),
    ] {
        let entries = layout_entries(variant);
        let count = |predicate: fn(&BindingType) -> bool| entries.iter().filter(|e| predicate(&e.ty)).count();
        assert_eq!(
            count(|ty| matches!(
                ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                }
            )),
            uniforms
        );
        assert_eq!(
            count(|ty| matches!(
                ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { .. },
                    ..
                }
            )),
            if variant == LightingVariant::Lights { 2 } else { 3 }
        );
        assert_eq!(count(|ty| matches!(ty, BindingType::Texture { .. })), images);
        assert_eq!(count(|ty| matches!(ty, BindingType::Sampler(_))), samplers);
        let profile = entries.iter().find(|e| e.binding == 23);
        if variant == LightingVariant::Lights {
            assert!(profile.is_none());
        } else {
            let profile = profile.unwrap();
            assert_eq!(profile.visibility, ShaderStages::FRAGMENT);
            assert!(matches!(
                profile.ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    ..
                }
            ));
        }
    }
}

#[test]
fn screen_reflections_preserve_existing_shadows_and_probe_fallback() {
    // Original non-cookie rows restored verbatim.
    for (limit, others, eligible, expected) in [
        (16, 10, true, LightingVariant::UnshadowedReflections),
        (19, 10, true, LightingVariant::Shadowed),
        (20, 10, true, LightingVariant::ShadowedReflections),
        (15, 6, true, LightingVariant::Shadowed),
        (16, 6, true, LightingVariant::ShadowedReflections),
        (16, 11, false, LightingVariant::Unshadowed),
    ] {
        assert_eq!(LightingVariant::choose(true, limit, others, eligible, false), expected);
    }

    // Active cookies apply SSR -> cookies -> shadows drop order.
    for (limit, others, eligible, expected) in [
        (16, 10, true, LightingVariant::UnshadowedCookies),
        (17, 10, true, LightingVariant::UnshadowedCookiesReflections),
        (19, 10, true, LightingVariant::Shadowed),
        (20, 10, true, LightingVariant::ShadowedCookies),
        (21, 10, true, LightingVariant::ShadowedCookiesReflections),
        (15, 6, true, LightingVariant::Shadowed),
        (16, 6, true, LightingVariant::ShadowedCookies),
        (17, 6, true, LightingVariant::ShadowedCookiesReflections),
        (16, 11, false, LightingVariant::Unshadowed),
    ] {
        assert_eq!(LightingVariant::choose(true, limit, others, eligible, true), expected);
    }
}

#[test]
fn lighting_variants_count_the_canonical_lookup_once() {
    use acacia_rhi::{BindingType, SamplerBindingType, ShaderStages};
    for (variant, images, samplers) in [
        (LightingVariant::Lights, 0, 0),
        (LightingVariant::Unshadowed, 5, 2),
        (LightingVariant::Shadowed, 9, 4),
    ] {
        let entries = layout_entries(variant);
        assert_eq!(
            entries
                .iter()
                .filter(|entry| matches!(entry.ty, BindingType::Texture { .. }))
                .count(),
            images
        );
        assert_eq!(
            entries
                .iter()
                .filter(|entry| matches!(entry.ty, BindingType::Sampler(_)))
                .count(),
            samplers
        );
        assert!(entries.iter().all(|entry| entry.visibility == ShaderStages::FRAGMENT));
        if variant == LightingVariant::Lights {
            assert!(entries.iter().all(|entry| entry.binding != 13 && entry.binding != 14));
        }
        if variant.lit_by_environment() {
            assert!(matches!(
                entries.iter().find(|entry| entry.binding == 13).unwrap().ty,
                BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D3,
                    multisampled: false
                }
            ));
            assert!(matches!(
                entries.iter().find(|entry| entry.binding == 14).unwrap().ty,
                BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    ..
                }
            ));

            let lookup = entries.iter().find(|entry| entry.binding == 18).unwrap();
            assert!(matches!(
                lookup.ty,
                BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2Array,
                    multisampled: false,
                }
            ));
            assert_eq!(
                entries.iter().find(|entry| entry.binding == 19).unwrap().ty,
                BindingType::Sampler(SamplerBindingType::Filtering)
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 7, false, false),
                LightingVariant::Shadowed
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 8, false, false),
                LightingVariant::Unshadowed
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 7, false, true),
                LightingVariant::Shadowed
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 8, false, true),
                LightingVariant::UnshadowedCookies
            );
            assert_eq!(
                LightingVariant::choose(true, 16, 11, false, true),
                LightingVariant::Unshadowed
            );
        }
    }
}

#[test]
fn cookie_budget_drops_log_once_per_cause() {
    use std::sync::{Arc, Mutex};
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<String>>>);
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Sink {
        fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
            let mut msg = String::new();
            struct Visitor<'a>(&'a mut String);
            impl tracing::field::Visit for Visitor<'_> {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if !self.0.is_empty() {
                        self.0.push(' ');
                    }
                    self.0.push_str(&format!("{}={value:?}", field.name()));
                }
            }
            event.record(&mut Visitor(&mut msg));
            self.0.lock().unwrap().push(msg);
        }
    }

    let capture = |f: &dyn Fn()| -> Vec<String> {
        let sink = Sink::default();
        let sub = tracing_subscriber::Registry::default().with(sink.clone());
        acacia_tracing_test_support::with_subscriber(sub, f);
        sink.0.lock().unwrap().clone()
    };

    let state = CookieDropWarnState::default();
    let first = capture(&|| {
        state.log_drops(16, true, true, LightingVariant::Unshadowed);
    });
    assert_eq!(
        first
            .iter()
            .filter(|line| line.contains("screen-space reflections dropped"))
            .count(),
        1,
        "SSR drop must log once: {first:?}"
    );
    assert_eq!(
        first
            .iter()
            .filter(|line| line.contains("light cookies dropped"))
            .count(),
        1,
        "cookies drop must log once: {first:?}"
    );
    assert_eq!(
        first.iter().filter(|line| line.contains("shadow maps dropped")).count(),
        1,
        "shadows drop must log once: {first:?}"
    );

    let second = capture(&|| {
        state.log_drops(16, true, true, LightingVariant::Unshadowed);
    });
    assert!(second.is_empty(), "repeated drops must not log again: {second:?}");
}
