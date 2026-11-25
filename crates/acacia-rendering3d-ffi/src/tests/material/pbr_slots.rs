use super::*;

fn write(lo: u64, hi: u64, slot: u8, words: &[u32]) -> StatusCode {
    // SAFETY: `words` is a live slice of `words.len()` values.
    unsafe { acacia_material_set_pbr_slot(lo, hi, slot, words.as_ptr(), words.len()) }
}

fn read(lo: u64, hi: u64, slot: u8, count: usize) -> Vec<u32> {
    let mut words = vec![0; count];
    assert_eq!(
        // SAFETY: `words` is a live, unaliased buffer of `count` values.
        unsafe { acacia_material_get_pbr_slot(lo, hi, slot, words.as_mut_ptr(), count) },
        StatusCode::Ok
    );
    words
}

#[test]
fn every_lobe_round_trips_and_updates_native_render_routing() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (lo, hi) = (91, 17);
        assert_eq!(
            acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5),
            StatusCode::Ok
        );
        assert_eq!(read(lo, hi, 16, 1), [0]);
        let scalar = 0.625_f32.to_bits();
        let texture = [0x00112233, 0x44556677, 0x8899aabb, 0xccddeeff];
        let groups = [
            (
                11,
                vec![
                    scalar, scalar, texture[0], texture[1], texture[2], texture[3], 1, 2, 3, 4,
                ],
            ),
            (
                12,
                vec![
                    scalar, scalar, scalar, scalar, texture[0], texture[1], texture[2], texture[3],
                ],
            ),
            (
                13,
                vec![
                    scalar,
                    scalar,
                    scalar,
                    scalar,
                    1.3_f32.to_bits(),
                    texture[0],
                    texture[1],
                    texture[2],
                    texture[3],
                ],
            ),
            (
                14,
                vec![
                    scalar, scalar, texture[0], texture[1], texture[2], texture[3],
                ],
            ),
            (
                15,
                vec![
                    scalar,
                    scalar,
                    scalar,
                    scalar,
                    scalar,
                    3_f32.to_bits(),
                    texture[0],
                    texture[1],
                    texture[2],
                    texture[3],
                ],
            ),
        ];
        for (slot, words) in &groups {
            assert_eq!(write(lo, hi, *slot, words), StatusCode::Ok);
            assert_eq!(read(lo, hi, *slot, words.len()), *words);
            // A lone clearcoat is a slab lobe the G-buffer holds, so it stays
            // deferred; a second lobe sends the surface forward, and
            // transmission to the transmissive pass.
            let path = match *slot {
                11 => 0,
                15 => 2,
                _ => 1,
            };
            assert_eq!(read(lo, hi, 16, 1), [path]);
        }
        let mat_id = helpers::material_id_from_halves(lo, hi);
        scope.with_mut(|world| {
            let store = world.resource::<MaterialStore>();
            let mat = store.get::<PbrMaterial>(mat_id).unwrap();
            assert_eq!(mat.lobe_flags, acacia_material::MATERIAL_LOBE_FLAGS);
            assert_eq!(mat.clearcoat, 0.625);
            assert_eq!(mat.clearcoat_roughness, 0.625);
            assert_eq!(mat.sheen_color, [0.625; 3]);
            assert_eq!(mat.specular_color, [0.625; 3]);
            assert_eq!(mat.ior, 1.3);
            assert_eq!(mat.anisotropy_rotation, 0.625);
            assert_eq!(mat.attenuation_color, [0.625; 3]);
            assert_eq!(mat.attenuation_distance, 3.0);
            assert_eq!(
                mat.transmission_texture
                    .as_ref()
                    .unwrap()
                    .id()
                    .uuid()
                    .as_bytes(),
                &[
                    0, 17, 34, 51, 68, 85, 102, 119, 136, 153, 170, 187, 204, 221, 238, 255
                ]
            );
        });
        assert_eq!(
            acacia_material_set_alpha_mode(lo, hi, 2, 0.0),
            StatusCode::Ok
        );
        assert_eq!(read(lo, hi, 16, 1), [3]);
    })
    .expect("no world is bound");
}

#[test]
fn core_slots_and_texture_clearing_round_trip() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (92, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        for (slot, count) in [
            (0, 1),
            (1, 1),
            (2, 3),
            (3, 1),
            (4, 1),
            (5, 1),
            (6, 4),
            (7, 4),
            (8, 4),
            (9, 1),
            (10, 1),
        ] {
            let words = vec![if slot == 10 { 1 } else { 0.75_f32.to_bits() }; count];
            assert_eq!(write(lo, hi, slot, &words), StatusCode::Ok);
            assert_eq!(read(lo, hi, slot, count), words);
            if count == 4 {
                assert_eq!(write(lo, hi, slot, &[0; 4]), StatusCode::Ok);
                assert_eq!(read(lo, hi, slot, 4), [0; 4]);
            }
        }
    })
    .expect("no world is bound");
}

#[test]
fn invalid_slot_width_and_read_only_writes_leave_material_unchanged() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (93, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        let before = read(lo, hi, 11, 10);
        assert_eq!(write(lo, hi, 11, &[1; 9]), StatusCode::InvalidArgument);
        assert_eq!(write(lo, hi, 255, &[1]), StatusCode::InvalidArgument);
        assert_eq!(write(lo, hi, 16, &[1]), StatusCode::InvalidArgument);
        assert_eq!(write(lo, hi, 10, &[2]), StatusCode::InvalidArgument);
        assert_eq!(
            // SAFETY: a null pointer is rejected before anything is read.
            unsafe { acacia_material_set_pbr_slot(lo, hi, 0, std::ptr::null(), 1) },
            StatusCode::InvalidArgument
        );
        let mut output = [0xdeadbeef; 11];
        assert_eq!(
            // SAFETY: `output` is a live, unaliased buffer of 11 values.
            unsafe { acacia_material_get_pbr_slot(lo, hi, 11, output.as_mut_ptr(), 11) },
            StatusCode::InvalidArgument
        );
        assert_eq!(output, [0xdeadbeef; 11]);
        assert_eq!(read(lo, hi, 11, 10), before);
        assert_eq!(read(lo, hi, 10, 1), [0]);
    })
    .expect("no world is bound");
}

#[test]
fn sampler_array_and_explicit_lobe_flags_round_trip_without_partial_writes() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (94, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        let words: Vec<u32> = (0..10).flat_map(|_| [2, 1, 1, 0, 1]).collect();
        assert_eq!(write(lo, hi, 17, &words), StatusCode::Ok);
        assert_eq!(read(lo, hi, 17, 50), words);
        let mut invalid = words.clone();
        invalid[49] = 2;
        assert_eq!(write(lo, hi, 17, &invalid), StatusCode::InvalidArgument);
        assert_eq!(read(lo, hi, 17, 50), words);
        let flags = acacia_material::MATERIAL_FLAG_TRANSMISSION;
        assert_eq!(write(lo, hi, 18, &[flags]), StatusCode::Ok);
        assert_eq!(read(lo, hi, 18, 1), [flags]);
        assert_eq!(read(lo, hi, 16, 1), [2]);
    })
    .expect("no world is bound");
}

#[test]
fn the_hair_model_round_trips_and_keeps_hair_in_the_g_buffer() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (95, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        assert_eq!(read(lo, hi, 19, 1), [0]);
        assert_eq!(
            read(lo, hi, 20, 3),
            [0.5_f32.to_bits(), 0.035_f32.to_bits(), 0]
        );
        assert_eq!(write(lo, hi, 19, &[3]), StatusCode::InvalidArgument);
        assert_eq!(write(lo, hi, 19, &[1]), StatusCode::Ok);
        let hair = [0.25_f32, -0.05, 0.75].map(f32::to_bits);
        assert_eq!(write(lo, hi, 20, &hair), StatusCode::Ok);
        assert_eq!(read(lo, hi, 20, 3), hair);
        // A specular tint sends a Standard surface forward; Hair has no
        // extension lobes to send it there.
        let specular = acacia_material::MATERIAL_FLAG_SPECULAR;
        assert_eq!(write(lo, hi, 18, &[specular]), StatusCode::Ok);
        assert_eq!(read(lo, hi, 16, 1), [0]);
        assert_eq!(write(lo, hi, 19, &[0]), StatusCode::Ok);
        assert_eq!(read(lo, hi, 16, 1), [1]);
    })
    .expect("no world is bound");
}

#[test]
fn the_eye_model_round_trips_and_keeps_the_eye_in_the_g_buffer() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (lo, hi) = (96, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        assert_eq!(read(lo, hi, 21, 2), [1.376_f32.to_bits(), 0]);
        let eye = [1.4_f32, 0.3].map(f32::to_bits);
        assert_eq!(write(lo, hi, 21, &eye), StatusCode::Ok);
        assert_eq!(read(lo, hi, 21, 2), eye);
        assert_eq!(write(lo, hi, 19, &[2]), StatusCode::Ok);
        assert_eq!(read(lo, hi, 19, 1), [2]);
        // The eye's lobes are its cornea and iris, so a specular tint keeps it
        // deferred.
        let specular = acacia_material::MATERIAL_FLAG_SPECULAR;
        assert_eq!(write(lo, hi, 18, &[specular]), StatusCode::Ok);
        assert_eq!(read(lo, hi, 16, 1), [0]);
        let mat_id = helpers::material_id_from_halves(lo, hi);
        scope.with_mut(|world| {
            let store = world.resource::<MaterialStore>();
            let mat = store.get::<PbrMaterial>(mat_id).unwrap();
            assert_eq!(mat.shading_model, acacia_material::ShadingModel::Eye);
            assert_eq!([mat.cornea_ior, mat.iris_depth], [1.4, 0.3]);
        });
    })
    .expect("no world is bound");
}

#[test]
fn subsurface_profile_round_trips_and_invalid_edits_are_atomic() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let (lo, hi) = (97, 17);
        acacia_material_create_pbr(lo, hi, 1.0, 1.0, 1.0, 1.0, 0.0, 0.5);
        let default = [0, 0, 0, 0, 1_f32.to_bits(), 1_f32.to_bits(), 0, 0, 0, 0];
        assert_eq!(read(lo, hi, 22, 10), default);
        let profile = [
            1,
            2,
            3,
            4,
            0.625_f32.to_bits(),
            0.25_f32.to_bits(),
            5,
            6,
            7,
            8,
        ];
        assert_eq!(write(lo, hi, 22, &profile), StatusCode::Ok);
        assert_eq!(read(lo, hi, 22, 10), profile);
        assert_eq!(read(lo, hi, 18, 1), [0]);
        assert_eq!(
            write(lo, hi, 18, &[acacia_material::MATERIAL_FLAG_CLEARCOAT]),
            StatusCode::InvalidArgument
        );
        assert_eq!(read(lo, hi, 18, 1), [0]);
        let mut invalid = profile;
        invalid[4] = f32::NAN.to_bits();
        assert_eq!(write(lo, hi, 22, &invalid), StatusCode::InvalidArgument);
        assert_eq!(read(lo, hi, 22, 10), profile);
        assert_eq!(write(lo, hi, 22, &default), StatusCode::Ok);
        assert_eq!(
            write(lo, hi, 18, &[acacia_material::MATERIAL_FLAG_TRANSMISSION]),
            StatusCode::Ok
        );
        assert_eq!(write(lo, hi, 22, &profile), StatusCode::InvalidArgument);
        assert_eq!(read(lo, hi, 22, 10), default);
    })
    .expect("no world is bound");
}
