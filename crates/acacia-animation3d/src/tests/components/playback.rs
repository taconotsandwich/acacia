use super::*;
use crate::montage::BlendParams;
use crate::montage::MontagePhase;
use crate::montage::MontageSection3D;
use acacia_animation_core::ParameterLayout;
use acacia_core::playback::PLAYBACK_RESULT_RETENTION;
use acacia_curve::Ease;

const ID: AssetId = AssetId::NIL;

fn blend(duration: f32) -> BlendParams {
    BlendParams {
        duration,
        curve: Ease::Linear,
    }
}

fn section(name: &str, next: Option<&str>) -> MontageSection3D {
    MontageSection3D {
        name: name.to_string(),
        clip: AssetId::NIL.into(),
        clip_start: 0.0,
        clip_end: 1.0,
        next_section: next.map(str::to_string),
        speed: 1.0,
        tags: Vec::new(),
    }
}

fn montage_on(slot: &str, blend_in: f32, blend_out: f32) -> Montage3D {
    Montage3D {
        slot: slot.to_string(),
        sections: vec![section("first", Some("last")), section("last", None)],
        duration: 2.0,
        blend_in: blend(blend_in),
        blend_out: blend(blend_out),
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    }
}

fn montage(blend_in: f32, blend_out: f32) -> Montage3D {
    montage_on("slot", blend_in, blend_out)
}

fn animator() -> Animator3D {
    Animator3D::new(ID, 0, &ParameterLayout::default())
}

fn play(animator: &mut Animator3D, montage: &Montage3D, replacement: SlotReplacement) -> PlaybackHandle {
    animator.play_loaded_montage(montage, ID, MontagePlayOptions::new(replacement))
}

fn advance(animator: &mut Animator3D, montage: &Montage3D, dt: f32) -> HashMap<String, Vec<ActiveMontageSample>> {
    let shared = Arc::new(montage.clone());
    let mut samples = HashMap::new();
    let mut ended = Vec::new();
    animator.advance_montages(
        dt,
        |_| MontageAssetState::Ready(Arc::clone(&shared)),
        &mut samples,
        &mut ended,
    );
    samples
}

fn state(result: PlaybackResult, contribution: PlaybackContribution) -> PlaybackStatus {
    PlaybackStatus::new(result, contribution)
}

#[test]
fn normal_completion_ends_the_result_before_the_fade_ends_the_contribution() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Active, PlaybackContribution::Active)
    );

    advance(&mut animator, &montage, 1.0);
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Active);

    let samples = advance(&mut animator, &montage, 1.0);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Completed, PlaybackContribution::Outgoing)
    );
    assert!(!crate::engine::animator_is_montage_active(&animator, "slot"));
    assert_eq!(samples["slot"].len(), 1);

    let samples = advance(&mut animator, &montage, 0.25);
    assert!((samples["slot"][0].weight - 0.5).abs() < 1e-5);

    let samples = advance(&mut animator, &montage, 0.25);
    assert!(!samples.contains_key("slot"));
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Completed, PlaybackContribution::None)
    );
    assert!(animator.outgoing_montages().is_empty());
}

#[test]
fn completion_without_a_blend_out_leaves_nothing_behind() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    advance(&mut animator, &montage, 1.0);
    let samples = advance(&mut animator, &montage, 1.0);
    assert!(!samples.contains_key("slot"));
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Completed, PlaybackContribution::None)
    );
    assert!(animator.montage_instances().is_empty());
    assert!(animator.outgoing_montages().is_empty());
}

#[test]
fn a_blended_out_cancel_is_terminal_at_once_and_keeps_contributing() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    advance(&mut animator, &montage, 0.1);

    animator.stop_playback(handle, PlaybackStop::BlendOut);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Cancelled, PlaybackContribution::Outgoing)
    );
    assert!(!crate::engine::animator_is_montage_active(&animator, "slot"));

    let samples = advance(&mut animator, &montage, 0.25);
    assert!((samples["slot"][0].weight - 0.5).abs() < 1e-5);
    advance(&mut animator, &montage, 0.25);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Cancelled, PlaybackContribution::None)
    );
}

#[test]
fn an_immediate_cancel_removes_the_pose_at_once() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    let revision = animator.playback_revision;
    animator.stop_playback(handle, PlaybackStop::Immediate);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Cancelled, PlaybackContribution::None)
    );
    assert!(animator.outgoing_montages().is_empty());
    assert_ne!(animator.playback_revision, revision);
}

#[test]
fn reject_keeps_the_playback_holding_the_slot() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let held = play(&mut animator, &montage, SlotReplacement::Reject);
    let refused = play(&mut animator, &montage, SlotReplacement::Reject);
    assert_eq!(
        animator.query_playback(refused),
        state(PlaybackResult::Rejected, PlaybackContribution::None)
    );
    assert_eq!(
        animator.query_playback(held),
        state(PlaybackResult::Active, PlaybackContribution::Active)
    );
    assert_eq!(animator.montage_instances()["slot"].handle, held);
}

#[test]
fn blend_out_replacement_keeps_the_old_pose_under_the_new_one_without_authority() {
    let montage = montage(0.5, 0.5);
    let mut animator = animator();
    let old = play(&mut animator, &montage, SlotReplacement::Reject);
    advance(&mut animator, &montage, 0.5);

    let new = play(&mut animator, &montage, SlotReplacement::BlendOut);
    assert_eq!(
        animator.query_playback(old),
        state(PlaybackResult::Interrupted, PlaybackContribution::Outgoing)
    );
    assert_eq!(
        animator.query_playback(new),
        state(PlaybackResult::Active, PlaybackContribution::Active)
    );
    assert_eq!(animator.montage_instances()["slot"].handle, new);

    let samples = advance(&mut animator, &montage, 0.25);
    let handles: Vec<_> = samples["slot"].iter().map(|sample| sample.handle).collect();
    assert_eq!(handles, [old, new]);
    assert!((samples["slot"][0].weight - 0.5).abs() < 1e-5);
    assert!((samples["slot"][1].weight - 0.5).abs() < 1e-5);

    assert_eq!(
        animator.jump_loaded_montage_to_section(old, &montage, "last"),
        Err(MontageSectionError::NotActive)
    );
    animator.stop_playback(old, PlaybackStop::BlendOut);
    assert_eq!(animator.query_playback(old).result, PlaybackResult::Interrupted);
    assert_eq!(animator.montage_instances()["slot"].handle, new);
    assert_eq!(animator.outgoing_montages().len(), 1);
}

#[test]
fn cut_replacement_drops_the_old_pose_at_once() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let old = play(&mut animator, &montage, SlotReplacement::Reject);
    let new = play(&mut animator, &montage, SlotReplacement::Cut);
    assert_eq!(
        animator.query_playback(old),
        state(PlaybackResult::Interrupted, PlaybackContribution::None)
    );
    let samples = advance(&mut animator, &montage, 0.1);
    assert_eq!(samples["slot"].len(), 1);
    assert_eq!(samples["slot"][0].handle, new);
}

#[test]
fn an_immediate_stop_ends_a_fade_without_changing_its_result() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    animator.stop_playback(handle, PlaybackStop::BlendOut);
    let revision = animator.playback_revision;
    animator.stop_playback(handle, PlaybackStop::Immediate);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Cancelled, PlaybackContribution::None)
    );
    assert!(animator.outgoing_montages().is_empty());
    assert_ne!(animator.playback_revision, revision);
}

#[test]
fn a_slot_keeps_a_bounded_number_of_fades() {
    let montage = montage(0.0, 5.0);
    let mut animator = animator();
    let first = play(&mut animator, &montage, SlotReplacement::BlendOut);
    let mut last = first;
    for _ in 0..MAX_OUTGOING_MONTAGES_PER_SLOT + 1 {
        last = play(&mut animator, &montage, SlotReplacement::BlendOut);
    }
    assert_eq!(animator.outgoing_montages().len(), MAX_OUTGOING_MONTAGES_PER_SLOT);
    assert_eq!(
        animator.query_playback(first),
        state(PlaybackResult::Interrupted, PlaybackContribution::None)
    );
    assert_eq!(animator.montage_instances()["slot"].handle, last);
}

#[test]
fn a_jump_keeps_the_playback_active_and_moves_its_completion() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    advance(&mut animator, &montage, 0.5);

    animator
        .jump_loaded_montage_to_section(handle, &montage, "last")
        .unwrap();
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Active);
    assert_eq!(animator.montage_instances()["slot"].current_section, 1);
    assert_eq!(
        animator.jump_loaded_montage_to_section(handle, &montage, "missing"),
        Err(MontageSectionError::UnknownSection)
    );

    advance(&mut animator, &montage, 1.0);
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Completed);
    assert_eq!(
        animator.jump_loaded_montage_to_section(handle, &montage, "first"),
        Err(MontageSectionError::NotActive)
    );
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Completed);
}

#[test]
fn a_relink_extends_a_playback_and_reports_unknown_sections() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    animator
        .montage_set_next_section(handle, &montage, "last", "first")
        .unwrap();
    for _ in 0..8 {
        advance(&mut animator, &montage, 0.5);
    }
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Active);
    assert_eq!(
        animator.montage_set_next_section(handle, &montage, "last", "missing"),
        Err(MontageSectionError::UnknownSection)
    );
    animator.stop_playback(handle, PlaybackStop::Immediate);
    assert_eq!(
        animator.montage_set_next_section(handle, &montage, "last", "first"),
        Err(MontageSectionError::NotActive)
    );
}

#[test]
fn results_outlive_many_updates_and_release_reclaims_them() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    animator.stop_playback(handle, PlaybackStop::Immediate);
    for _ in 0..1000 {
        advance(&mut animator, &montage, 0.1);
    }
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Cancelled);

    animator.release_playback(handle);
    assert_eq!(animator.query_playback(handle), PlaybackStatus::UNKNOWN);
}

#[test]
fn old_results_are_evicted_past_the_retention_bound() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let oldest = play(&mut animator, &montage, SlotReplacement::Cut);
    for _ in 0..PLAYBACK_RESULT_RETENTION {
        play(&mut animator, &montage, SlotReplacement::Cut);
    }
    assert_eq!(animator.query_playback(oldest).result, PlaybackResult::Interrupted);
    play(&mut animator, &montage, SlotReplacement::Cut);
    assert_eq!(animator.query_playback(oldest), PlaybackStatus::UNKNOWN);
}

#[test]
fn a_released_running_playback_keeps_playing_and_can_still_be_stopped() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    animator.release_playback(handle);
    assert_eq!(animator.query_playback(handle), PlaybackStatus::UNKNOWN);
    assert!(crate::engine::animator_is_montage_active(&animator, "slot"));
    advance(&mut animator, &montage, 0.5);
    assert!(crate::engine::animator_is_montage_active(&animator, "slot"));
    animator.stop_playback(handle, PlaybackStop::Immediate);
    assert!(!crate::engine::animator_is_montage_active(&animator, "slot"));
    assert_eq!(animator.query_playback(handle), PlaybackStatus::UNKNOWN);
}

#[test]
fn a_lost_asset_ends_playback_as_target_lost_and_a_loading_one_waits() {
    let montage = montage(0.0, 0.5);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    let (mut samples, mut ended) = (HashMap::new(), Vec::new());

    animator.advance_montages(0.5, |_| MontageAssetState::Loading, &mut samples, &mut ended);
    assert_eq!(animator.montage_instances()["slot"].cursor, 0.0);
    assert!(samples.is_empty());
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Active);

    animator.advance_montages(0.5, |_| MontageAssetState::Lost, &mut samples, &mut ended);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::TargetLost, PlaybackContribution::None)
    );
    assert!(animator.montage_instances().is_empty());
}

#[test]
fn a_reloaded_asset_without_the_current_section_loses_the_target() {
    let full = montage(0.0, 0.5);
    let mut shrunk = full.clone();
    shrunk.sections.truncate(1);
    let mut animator = animator();
    let handle = play(&mut animator, &full, SlotReplacement::Reject);
    animator.jump_loaded_montage_to_section(handle, &full, "last").unwrap();
    advance(&mut animator, &shrunk, 0.1);
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::TargetLost, PlaybackContribution::None)
    );
}

#[test]
fn a_reloaded_asset_without_the_linked_section_loses_the_target() {
    let full = montage(0.0, 0.5);
    let mut shrunk = full.clone();
    shrunk.sections.truncate(1);
    let mut animator = animator();
    let handle = play(&mut animator, &full, SlotReplacement::Reject);
    advance(&mut animator, &full, 0.5);
    let samples = advance(&mut animator, &shrunk, 0.6);
    assert!(samples.is_empty());
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::TargetLost, PlaybackContribution::None)
    );
}

#[test]
fn a_montage_with_no_sections_is_rejected() {
    let mut empty = montage(0.0, 0.0);
    empty.sections.clear();
    let mut animator = animator();
    let handle = play(&mut animator, &empty, SlotReplacement::Cut);
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Rejected);
    assert!(!crate::engine::animator_is_montage_active(&animator, "slot"));
}

#[test]
fn an_issued_handle_reads_active_until_its_request_applies() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = animator.issue_playback();
    assert!(handle.is_valid());
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Active, PlaybackContribution::None)
    );
    animator.play_montage_as(handle, &montage, ID, MontagePlayOptions::new(SlotReplacement::Reject));
    assert_eq!(
        animator.query_playback(handle),
        state(PlaybackResult::Active, PlaybackContribution::Active)
    );

    let refused = animator.issue_playback();
    animator.play_montage_as(refused, &montage, ID, MontagePlayOptions::new(SlotReplacement::Reject));
    assert_eq!(animator.query_playback(refused).result, PlaybackResult::Rejected);
}

#[test]
fn releasing_an_owner_stops_its_playbacks_its_way_and_reclaims_its_results() {
    let fading = montage_on("fading", 0.0, 0.5);
    let cut = montage_on("cut", 0.0, 0.5);
    let other = montage_on("other", 0.0, 0.5);
    let owner = acacia_core::engine::playback_owner_from_raw(9);
    let mut animator = animator();
    let options = MontagePlayOptions {
        owner,
        ..MontagePlayOptions::new(SlotReplacement::Reject)
    };
    let fading_handle = animator.play_loaded_montage(&fading, ID, options);
    let cut_handle = animator.play_loaded_montage(
        &cut,
        ID,
        MontagePlayOptions {
            on_owner_exit: PlaybackStop::Immediate,
            ..options
        },
    );
    let other_handle = play(&mut animator, &other, SlotReplacement::Reject);
    let finished = animator.play_loaded_montage(&montage(0.0, 0.0), ID, options);
    animator.stop_playback(finished, PlaybackStop::Immediate);

    animator.release_owner(owner);

    for handle in [fading_handle, cut_handle, finished] {
        assert_eq!(animator.query_playback(handle), PlaybackStatus::UNKNOWN);
    }
    assert!(!crate::engine::animator_is_montage_active(&animator, "fading"));
    assert!(!crate::engine::animator_is_montage_active(&animator, "cut"));
    assert!(crate::engine::animator_is_montage_active(&animator, "other"));
    assert_eq!(animator.query_playback(other_handle).result, PlaybackResult::Active);
    let outgoing = animator.outgoing_montages();
    assert_eq!(outgoing.len(), 1);
    assert_eq!(outgoing[0].instance.handle, fading_handle);
    assert_eq!(outgoing[0].instance.phase, MontagePhase::BlendOut);
    assert_eq!(animator.playbacks.active_owned_by(owner).count(), 0);
}

#[test]
fn releasing_no_owner_stops_nothing() {
    let montage = montage(0.0, 0.0);
    let mut animator = animator();
    let handle = play(&mut animator, &montage, SlotReplacement::Reject);
    animator.release_owner(PlaybackOwner::NONE);
    assert_eq!(animator.query_playback(handle).result, PlaybackResult::Active);
}

#[test]
fn playbacks_ending_on_one_update_record_results_in_slot_order() {
    let slots = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let montages: Vec<_> = slots.iter().map(|slot| montage_on(slot, 0.0, 0.0)).collect();
    let run = || {
        let mut animator = animator();
        for montage in &montages {
            play(&mut animator, montage, SlotReplacement::Reject);
        }
        let shared = Arc::new(montages[0].clone());
        let (mut samples, mut ended) = (HashMap::new(), Vec::new());
        for _ in 0..2 {
            animator.advance_montages(
                1.0,
                |_| MontageAssetState::Ready(Arc::clone(&shared)),
                &mut samples,
                &mut ended,
            );
        }
        animator.playbacks.clone()
    };
    let expected = run();
    for _ in 0..16 {
        assert_eq!(run(), expected);
    }
}
