//! Full-frame sunlight agrees with the CPU atmosphere model.
use super::surface::SurfaceScene;
use acacia_gpu::GpuDevice;
use acacia_light3d::AtmosphereLight;

pub fn qualify(gpu: &GpuDevice) {
    let shaders = super::physical::library(gpu);
    for samples in [1, 4] {
        for scale in [1.0, 0.75] {
            for forward in [false, true] {
                for (altitude, role) in [
                    (0.0, AtmosphereLight::Primary),
                    (20_000.0, AtmosphereLight::Secondary),
                ] {
                    let scene = SurfaceScene {
                        base_color: [0.5, 0.5, 0.5, 1.0],
                        samples,
                        scale,
                        forward,
                        transmission: 0.0,
                        kind: acacia_material::MaterialPipelineKind::Pbr,
                        altitude,
                        role,
                    };
                    let actual = scene.render(gpu, &shaders, false);
                    let reference = scene.render(gpu, &shaders, true);
                    let error = actual
                        .iter()
                        .zip(reference)
                        .map(|(a, b)| a.abs_diff(b))
                        .max()
                        .unwrap();
                    eprintln!("atmosphere tint {samples}x scale={scale} forward={forward} altitude={altitude}: {actual:?} reference={reference:?} error={error}");
                    assert!(reference[0] > 20, "reference surface must receive light");
                    assert!(
                        error == 0,
                        "atmosphere light differs from attenuated reference by {error}"
                    );
                }
            }
        }
    }
}
