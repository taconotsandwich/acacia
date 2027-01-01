use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use crate::clip::streaming::{ClipSegment, ClipSegmentLoader};
use crate::clip_source::{ClipSamplingContext, ClipSamplingScratch};
use acacia_core::{Asset, AssetState, Vector3};
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use acacia_loader::TomlCatalog;

#[test]
fn restarting_a_state_drops_its_held_pose_while_the_first_segment_is_pending() {
    let id = AssetId::new();
    let mut source = AnimationClip3D::new(AssetId::NIL, 2.0, 30.0);
    source.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![
                CurveKey::new(0.0, Vector3::ZERO),
                CurveKey::new(2.0, Vector3::new(2.0, 0.0, 0.0)),
            ],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
        scales: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
    });
    let baked = source.segmented(id, "", 1.0).unwrap();
    let mut server = clip_server();
    server.register_loader(ClipSegmentLoader);
    crate::test_assets::load(&mut server, id, &baked.clip);
    let first = &baked.segments[0];
    let second = &baked.segments[1];
    server.add_catalog(
        TomlCatalog::from_toml(&format!(
            "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n\
         [[entries]]\nasset_id = '{}'\ntype_name = '{}'\ncontent_group = 1\noffset = 0\n\
         compressed_size = 0\nuncompressed_size = 0\ndependencies = ['{id}']\n\
         keys = ['project://first.acaciadata']\n",
            first.id,
            ClipSegment::TYPE_NAME,
        ))
        .unwrap(),
    );
    let pending = server.load_from_bytes::<ClipSegment>(first.id, &first.bytes);
    assert_eq!(pending.state(), AssetState::Loading);
    crate::test_assets::add_asset_catalog(
        &mut server,
        &[("project://second.acaciadata", second.id, ClipSegment::TYPE_NAME)],
    );
    assert!(
        server
            .load_from_bytes::<ClipSegment>(second.id, &second.bytes)
            .get()
            .is_some()
    );

    let graph = compile(Vec::new(), vec![clip(1, id), channel(2, vec![state("a", 1)])], 2);
    let mut player = Player::new(server, graph);
    let mut scratch = ClipSamplingScratch::default();
    close(step_streamed(&mut player, &mut scratch), 0.0);
    let offset = cursor_offset(&player.graph, id);
    write_f32(&mut player.instance.state, offset, 1.0);
    close(step_streamed(&mut player, &mut scratch), 1.0 + DT);

    player.play(2, 0, 0.0);
    close(step_streamed(&mut player, &mut scratch), 0.0);
    close(player.cursor(id), DT);
    assert_eq!(pending.state(), AssetState::Loading);
}

fn step_streamed(player: &mut Player, scratch: &mut ClipSamplingScratch) -> f32 {
    let mut ctx = make_ctx(&player.skeleton);
    ctx.delta_time = DT;
    ctx.asset_server = Some(&player.server);
    ctx.sampling = ClipSamplingContext::new(AssetId::NIL, std::mem::take(scratch));
    let mut arena = PoseArena::new(player.graph.max_concurrent_poses, 1);
    let result = evaluate_detailed_with_instance(
        &player.graph.nodes,
        &mut player.instance,
        &player.params,
        &mut arena,
        &ctx,
    );
    let x = arena.slot(result.output_slot.expect("graph output")).transforms[0]
        .translation
        .x;
    *scratch = ctx.sampling.into_scratch();
    x
}
