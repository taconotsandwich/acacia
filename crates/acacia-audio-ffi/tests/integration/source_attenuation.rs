use acacia_audio::{Audio, AudioAttenuationMode, AudioCommand, AudioSource2D, AudioSource3D, engine::AudioState};
use acacia_audio_ffi::ffi_types::{FfiAudioAttenuationPoint as Point, FfiAudioSource};
use acacia_audio_ffi::*;
use acacia_audio_mixer::components::AudioSourceComponent as _;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::support::{blank_source_data, kept, make_audio_handle, reset_dispatch_state, source_world, written};

type ReadCurve = unsafe extern "C" fn(FfiEntity, *mut Point, i32) -> i32;
type WriteCurve = unsafe extern "C" fn(FfiEntity, f32, f32, u8, *const Point, u32) -> StatusCode;

/// One dimension's source attenuation exports.
struct Api {
    read: ReadCurve,
    write: WriteCurve,
    is_3d: bool,
}

fn apis() -> [Api; 2] {
    [
        Api {
            read: acacia_audio_source2d_get_attenuation_curve,
            write: acacia_audio_source2d_set_attenuation,
            is_3d: false,
        },
        Api {
            read: acacia_audio_source3d_get_attenuation_curve,
            write: acacia_audio_source3d_set_attenuation,
            is_3d: true,
        },
    ]
}

fn points() -> [Point; 2] {
    [
        Point {
            distance: 1.0,
            gain: 1.0,
        },
        Point {
            distance: 11.0,
            gain: 0.25,
        },
    ]
}

impl Api {
    /// Replaces the source attenuation with `count` points read from `points`.
    fn write_raw(
        &self,
        entity: FfiEntity,
        (min, max, mode): (f32, f32, u8),
        points: *const Point,
        count: u32,
    ) -> StatusCode {
        // SAFETY: every caller passes `points` as `count` readable points,
        // or as a pointer the export must refuse before reading it.
        unsafe { (self.write)(entity, min, max, mode, points, count) }
    }

    fn write(&self, entity: FfiEntity, min: f32, max: f32, points: &[Point]) -> StatusCode {
        self.write_raw(entity, (min, max, 4), points.as_ptr(), points.len() as u32)
    }

    fn data(&self, entity: FfiEntity) -> FfiAudioSource {
        let (status, data) = kept(blank_source_data(), |out| {
            if self.is_3d {
                acacia_audio_source3d_get(entity, out)
            } else {
                acacia_audio_source2d_get(entity, out)
            }
        });
        assert_eq!(status, StatusCode::Ok);
        data
    }

    fn edit(&self, entity: FfiEntity, data: &FfiAudioSource) -> StatusCode {
        if self.is_3d {
            acacia_audio_source3d_set(entity, Some(data))
        } else {
            acacia_audio_source2d_set(entity, Some(data))
        }
    }

    fn play(&self, entity: FfiEntity, asset: u64) -> Result<u32, StatusCode> {
        written(|out| {
            // SAFETY: every pointer argument is null with a zero length.
            unsafe {
                if self.is_3d {
                    acacia_audio_source3d_play(
                        entity,
                        asset,
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        None,
                        None,
                        std::ptr::null(),
                        0,
                        out,
                    )
                } else {
                    acacia_audio_source2d_play(
                        entity,
                        asset,
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        std::ptr::null(),
                        0,
                        None,
                        None,
                        None,
                        std::ptr::null(),
                        0,
                        out,
                    )
                }
            }
        })
    }

    /// The point count a read reports, writing nothing.
    fn count(&self, entity: FfiEntity) -> i32 {
        // SAFETY: a null output asks for the count and is never written.
        unsafe { (self.read)(entity, std::ptr::null_mut(), 0) }
    }

    fn curve(&self, entity: FfiEntity) -> Vec<(f32, f32)> {
        let count = self.count(entity);
        assert!(count >= 0);
        let mut points = vec![
            Point {
                distance: -1.0,
                gain: -1.0
            };
            count as usize
        ];
        // SAFETY: `points` holds `count` writable points.
        let written = unsafe { (self.read)(entity, points.as_mut_ptr(), count) };
        assert_eq!(written, count);
        points.into_iter().map(|point| (point.distance, point.gain)).collect()
    }
}

#[test]
fn source_curves_copy_caller_storage_and_read_through_deferred_edits_and_playback() {
    for deferred in [false, true] {
        for api in apis() {
            reset_dispatch_state();
            let (mut world, rx) = source_world();
            let entity = world.spawn();
            world.add_component(entity, AudioSource2D::default());
            world.add_component(entity, AudioSource3D::default());
            let ffi = entity.into();
            enter_world(&mut world, |scope| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }
                let mut points = points();
                assert_eq!(api.write(ffi, 1.0, 20.0, &points), StatusCode::Ok);
                points.fill(Point {
                    distance: f32::NAN,
                    gain: f32::NAN,
                });
                assert_eq!(api.curve(ffi), [(1.0, 1.0), (11.0, 0.25)]);
                let mut short = Point {
                    distance: -4.0,
                    gain: -8.0,
                };
                // SAFETY: `short` is one writable point.
                assert_eq!(unsafe { (api.read)(ffi, &mut short, 1) }, 2);
                assert_eq!((short.distance, short.gain), (-4.0, -8.0));
                let mut data = api.data(ffi);
                data.volume = 0.35;
                assert_eq!(api.edit(ffi, &data), StatusCode::Ok);
                assert_eq!(api.curve(ffi), [(1.0, 1.0), (11.0, 0.25)]);
                assert!(api.play(ffi, make_audio_handle()).is_ok());
                let AudioCommand::PlayVoice { start, .. } = rx.try_recv().unwrap() else {
                    panic!("expected play")
                };
                assert_eq!(start.volume, 0.35);
                let spatial = start.spatial.unwrap();
                assert_eq!(
                    acacia_audio_spatial::engine::attenuation_gain(
                        &spatial.attenuation_model,
                        6.0,
                        spatial.min_distance,
                        spatial.max_distance
                    ),
                    0.625
                );
                if deferred {
                    end_script_overlay();
                    exit_deferred();
                    scope.with_mut(flush_core_commands);
                }
                assert_eq!(api.curve(ffi), [(1.0, 1.0), (11.0, 0.25)]);
                assert_eq!(api.data(ffi).volume, 0.35);
                reset_dispatch_state();
            })
            .expect("no world is bound");
        }
    }
}

#[test]
fn source_curve_rejections_preserve_prior_data_and_pending_changes() {
    for deferred in [false, true] {
        for api in apis() {
            reset_dispatch_state();
            let (mut world, _rx) = source_world();
            let entity = world.spawn();
            world.add_component(entity, AudioSource2D::default());
            world.add_component(entity, AudioSource3D::default());
            let memory = AudioState::of(&world.resource::<Audio>()).memory();
            let ffi = entity.into();
            enter_world(&mut world, |scope| {
                if deferred {
                    enter_deferred();
                    begin_script_overlay();
                }
                let points = points();
                assert_eq!(api.write(ffi, 1.0, 20.0, &points), StatusCode::Ok);
                for (mode, min, max, count) in [
                    (0, 1.0, 20.0, 2),
                    (255, 1.0, 20.0, 0),
                    (4, 0.0, 20.0, 2),
                    (4, 20.0, 1.0, 2),
                ] {
                    assert_eq!(
                        api.write_raw(ffi, (min, max, mode), points.as_ptr(), count),
                        StatusCode::InvalidArgument
                    );
                }
                for (curve, count) in [(points.as_ptr(), 4097), (std::ptr::null(), 2)] {
                    assert_eq!(
                        api.write_raw(ffi, (1.0, 20.0, 4), curve, count),
                        StatusCode::InvalidArgument
                    );
                }
                for points in [
                    [points[1], points[0]],
                    [
                        Point {
                            distance: f32::NAN,
                            gain: 1.0,
                        },
                        points[1],
                    ],
                    [
                        points[0],
                        Point {
                            distance: 11.0,
                            gain: 1.1,
                        },
                    ],
                ] {
                    assert_eq!(api.write(ffi, 1.0, 20.0, &points), StatusCode::InvalidArgument);
                }
                memory.set_limit(None, memory.usage(None).reserved_bytes).unwrap();
                assert_ne!(api.write(ffi, 2.0, 30.0, &points), StatusCode::Ok);
                assert_eq!(api.curve(ffi), [(1.0, 1.0), (11.0, 0.25)]);
                let data = api.data(ffi);
                assert_eq!((data.min_distance, data.max_distance), (1.0, 20.0));
                // SAFETY: a negative capacity is refused before `out` is used.
                assert_eq!(unsafe { (api.read)(ffi, std::ptr::null_mut(), -1) }, -1);
                if deferred {
                    end_script_overlay();
                    exit_deferred();
                    scope.with_mut(flush_core_commands);
                }
                assert_eq!(api.curve(ffi), [(1.0, 1.0), (11.0, 0.25)]);
                reset_dispatch_state();
            })
            .expect("no world is bound");
        }
    }
}

#[test]
fn source_curve_ordering_does_not_resurrect_cleared_curves() {
    for api in apis() {
        reset_dispatch_state();
        let (mut world, _rx) = source_world();
        let entity = world.spawn();
        let mut two = AudioSource2D::default();
        let mut three = AudioSource3D::default();
        two.settings_mut().attenuation_model = AudioAttenuationMode::Custom {
            curve: vec![(2.0, 0.8).into()],
        };
        three.settings_mut().attenuation_model = two.settings().attenuation_model.clone();
        world.add_component(entity, two);
        world.add_component(entity, three);
        let ffi = entity.into();
        enter_world(&mut world, |scope| {
            assert_eq!(api.curve(ffi), [(2.0, 0.8)]);
            enter_deferred();
            begin_script_overlay();
            let points = points();
            assert_eq!(api.write(ffi, 1.0, 20.0, &points), StatusCode::Ok);
            let mut data = api.data(ffi);
            data.falloff_model = 0;
            assert_eq!(api.edit(ffi, &data), StatusCode::Ok);
            assert!(api.curve(ffi).is_empty());
            data.falloff_model = 4;
            assert_eq!(api.edit(ffi, &data), StatusCode::Ok);
            assert!(api.curve(ffi).is_empty());
            end_script_overlay();
            exit_deferred();
            scope.with_mut(flush_core_commands);
            assert!(api.curve(ffi).is_empty());
            enter_deferred();
            begin_script_overlay();
            assert_eq!(api.write(ffi, 1.0, 20.0, &points), StatusCode::Ok);
            assert_eq!(api.write(ffi, 2.0, 30.0, &points[1..]), StatusCode::Ok);
            assert_eq!(api.curve(ffi), [(11.0, 0.25)]);
            end_script_overlay();
            exit_deferred();
            scope.with_mut(flush_core_commands);
            assert_eq!(api.curve(ffi), [(11.0, 0.25)]);
            let empty = scope.with_mut(|world| world.spawn()).into();
            assert_eq!(api.write(empty, 1.0, 20.0, &points), StatusCode::ComponentNotFound);
            assert_eq!(api.count(empty), -1);
            assert!(scope.with_mut(|world| world.despawn(entity)));
            assert_eq!(api.write(ffi, 1.0, 20.0, &points), StatusCode::EntityDead);
            assert_eq!(api.count(ffi), -1);
            reset_dispatch_state();
        })
        .expect("no world is bound");
    }
}
