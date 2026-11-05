use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_ui_paint::{UiDrawList, UiGradientRamps, UiOverlayDrawList};

use super::{CanvasMode, SIZE, assert_pixel, gallery, pixel, render_configured};

fn gradient(
    gpu: &GpuDevice,
    kind: &str,
    alpha: f32,
    end_fraction: f32,
    opacity: f32,
    effect: &str,
) -> Vec<u8> {
    let end_alpha = alpha * end_fraction;
    let css = format!(
        "#image {{ display: none; }} #gradient {{ position: absolute; left: 0; top: 0; \
         width: 64px; height: 64px; background-image: {kind}-gradient(\
         rgba(255,255,255,{alpha}), rgba(24,96,255,{end_alpha})); opacity: {opacity}; {effect} }}"
    );
    let mut authored = gallery::authored(&css, "<div id=\"gradient\"></div>", false, SIZE);
    let list = authored.remove_resource::<UiDrawList>().unwrap();
    let entries = authored.remove_resource::<UiOverlayDrawList>().unwrap();
    let ramps = authored.remove_resource::<UiGradientRamps>().unwrap();
    render_configured(
        gpu,
        list,
        TextureFormat::Rgba8UnormSrgb,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(ramps);
        },
    )
}

#[test]
fn faint_gradient_stops_preserve_the_precision_of_equivalent_element_opacity() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for kind in ["linear", "radial"] {
        for alpha in [0.0, 0.02, 0.2, 1.0] {
            for end_fraction in [0.0, 0.25] {
                for effect in ["", "filter: opacity(100%);"] {
                    let stops = gradient(&gpu, kind, alpha, end_fraction, 1.0, effect);
                    let opacity = gradient(&gpu, kind, 1.0, end_fraction, alpha, effect);
                    for y in 2..62 {
                        for x in 2..62 {
                            assert_pixel(&stops, [x, y], pixel(&opacity, [x, y]), 2);
                        }
                    }
                }
            }
        }
    }
}
