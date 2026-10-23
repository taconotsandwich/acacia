//! Temporal reconstruction at the output resolution preserves details
//! between the lower-resolution render texels.

use acacia_gpu::GpuDevice;
use acacia_material::UnlitMaterial;

use super::temporal_aa::TemporalView;

fn settled_edge(gpu: &GpuDevice, samples: u32, scale: f32) -> [[f32; 3]; 2] {
    let mut view = TemporalView::new(gpu, samples, scale);
    view.spawn_quad(
        UnlitMaterial {
            base_color: [0.0, 0.0, 1.0, 1.0],
            ..Default::default()
        },
        33.0,
        10.0,
    );
    view.resolve_temporally();
    view.frames(gpu, 96);
    let frames = view.frames(gpu, 32);
    std::array::from_fn(|side| {
        std::array::from_fn(|channel| {
            frames
                .iter()
                .map(|row| row[32 + side][channel])
                .sum::<f32>()
                / frames.len() as f32
        })
    })
}

#[test]
fn a_half_resolution_view_reconstructs_an_edge_between_render_texels() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut failures = Vec::new();
    // Resolving four samples prefilters each render pixel before TAA reads
    // it. At half scale that footprint spans two output pixels.
    for (samples, tolerance) in [(1, 0.12), (4, 0.18)] {
        let native = settled_edge(&gpu, samples, 1.0);
        assert!(native[0][0] > native[1][0] + 0.3);
        assert!(native[1][2] > native[0][2] + 0.3);
        let upscaled = settled_edge(&gpu, samples, 0.5);
        for side in 0..2 {
            // Native TAA also softens an edge. A reconstruction may be
            // sharper; only additional colour leaking across it is loss.
            let (dominant, other) = if side == 0 { (0, 2) } else { (2, 0) };
            let difference = (native[side][dominant] - upscaled[side][dominant])
                .max(upscaled[side][other] - native[side][other]);
            if difference >= tolerance {
                failures.push(format!(
                    "at {samples}x column {}: output {upscaled:?}, native {native:?}, \
                     additional blur {difference} must be below {tolerance}",
                    32 + side,
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
