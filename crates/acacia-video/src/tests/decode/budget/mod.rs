use super::*;

/// The shape the plan asked for: a total stated in threads, divided rather
/// than handed to each decoder whole.
#[test]
fn the_budget_divides_the_hosts_threads_between_the_decoders_it_expects() {
    let budget = DecodeBudget::with_threads(16, 4);
    assert_eq!(budget.threads_per_decoder().get(), 4);
    assert_eq!(budget.max_decoders(), DecodeBudget::MAX_DECODERS);
}

/// A decoder with no thread is not a decoder, so the floor wins and the host
/// oversubscribes rather than refusing to play.
#[test]
fn a_host_too_small_to_share_still_gives_every_decoder_one_thread() {
    assert_eq!(
        DecodeBudget::with_threads(2, 4).threads_per_decoder().get(),
        1
    );
    assert_eq!(
        DecodeBudget::with_threads(0, 4).threads_per_decoder().get(),
        1
    );
    assert_eq!(
        DecodeBudget::with_threads(4, 0).threads_per_decoder().get(),
        4
    );
}

#[test]
fn reservations_are_counted_and_returned_when_they_drop() {
    let budget = Arc::new(DecodeBudget::with_threads(16, 4));
    let mut held = Vec::new();
    for _ in 0..DecodeBudget::MAX_DECODERS {
        held.push(budget.reserve().expect("room while under the cap"));
    }
    assert_eq!(budget.live_decoders(), DecodeBudget::MAX_DECODERS);
    assert_eq!(held[0].threads().get(), 4);

    let full = budget
        .reserve()
        .expect_err("one past the cap has nowhere to go");
    assert!(matches!(full, VideoError::Capacity(_)), "{full:?}");

    held.pop();
    assert_eq!(budget.live_decoders(), DecodeBudget::MAX_DECODERS - 1);
    budget.reserve().expect("the room came back");
}

/// The refusal has to name what was hit. A game that reads only the count
/// cannot tell a small host from a busy one.
#[test]
fn a_full_budget_reports_both_numbers() {
    let budget = Arc::new(DecodeBudget::with_threads(16, 4));
    let _held = (0..DecodeBudget::MAX_DECODERS)
        .map(|_| budget.reserve().expect("room"))
        .collect::<Vec<_>>();
    let message = budget.reserve().expect_err("full").to_string();
    assert!(
        message.contains(&DecodeBudget::MAX_DECODERS.to_string()),
        "{message}"
    );
    assert!(message.contains("thread"), "{message}");
}

/// Capacity is retryable and the retry is the caller's: the room comes back
/// when another surface stops, which is a thing a game does.
#[test]
fn running_out_of_budget_is_retryable_and_is_not_a_decode_failure() {
    let error = VideoError::Capacity("full".into());
    assert_eq!(error.category(), crate::error::VideoErrorCategory::Capacity);
    assert!(error.category().is_retryable());
}

/// Zero is what every decoder here reads as "take the whole machine", so the
/// type that carries the count must not be able to hold it.
#[test]
fn a_thread_count_is_never_zero_and_never_past_what_rav1d_accepts() {
    assert_eq!(DecodeThreads::new(0).get(), 1);
    assert_eq!(DecodeThreads::default().get(), 1);
    assert_eq!(DecodeThreads::new(3).get(), 3);
    assert_eq!(DecodeThreads::new(u32::MAX).get(), DecodeThreads::MAX);
}

/// Whatever the host, a handful of surfaces stays inside the half-machine the
/// budget claims, and no host leaves a decoder without a thread.
#[test]
fn every_plausible_host_lands_inside_its_own_budget() {
    for cores in [1u32, 2, 4, 8, 12, 16, 27, 64, 128] {
        let video_threads = cores / 2;
        let budget = DecodeBudget::with_threads(video_threads, DecodeBudget::SHARED_BETWEEN);
        let each = budget.threads_per_decoder().get();
        assert!(each >= 1, "{cores} cores gave a decoder no thread");
        let shared = each * DecodeBudget::SHARED_BETWEEN;
        // Above eight processors the budget is what it claims: at most half the
        // machine across the surfaces it is shared between. At or below it the
        // floor is what binds, and four decode threads is the whole of it.
        assert!(
            shared <= video_threads.max(DecodeBudget::SHARED_BETWEEN),
            "{cores} cores gave {shared} decode threads across {} surfaces",
            DecodeBudget::SHARED_BETWEEN
        );
    }
}

/// A world of its own per budget, which is what stops one document's video
/// wall refusing another's.
#[test]
fn two_worlds_do_not_share_a_cap() {
    let first = Arc::new(DecodeBudget::for_host());
    let second = Arc::new(DecodeBudget::for_host());
    let _held = (0..DecodeBudget::MAX_DECODERS)
        .map(|_| first.reserve().expect("room in the first world"))
        .collect::<Vec<_>>();
    assert!(first.reserve().is_err());
    second.reserve().expect("the second world is untouched");
}
