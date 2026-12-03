use super::*;

/// The draws are xorshift64*, so one seed plays the same choices on every
/// platform and run.
#[test]
fn a_seed_draws_the_same_sequence_everywhere() {
    let mut random = Random::new(42);
    let draws: Vec<usize> = (0..4).map(|_| random.index(1_000_000)).collect();
    assert_eq!(draws, [693_600, 505_498, 217_846, 728_735]);
    let mut zero = Random::new(0);
    assert_eq!([zero.index(1_000_000), zero.index(1_000_000)], [395_165, 551_517]);
}

#[test]
fn unit_draws_stay_in_the_unit_interval() {
    let mut random = Random::new(7);
    for _ in 0..4096 {
        let unit = random.unit();
        assert!((0.0..1.0).contains(&unit), "{unit}");
    }
}

#[test]
fn random_no_repeat_never_plays_the_same_entry_twice_in_a_row() {
    let memory = AudioMemory::default();
    let mut selections = Selections::default();
    let mut random = Random::new(9);
    for count in [2, 3, 5] {
        let name = format!("no repeat {count}");
        let mut seen = vec![false; count];
        let mut last = None;
        for _ in 0..256 {
            let selected = selections
                .prepare(&name, SelectionMode::RandomNoRepeat, count, &memory)
                .unwrap()
                .choose(SelectionMode::RandomNoRepeat, count, &mut random);
            assert!(selected < count, "{selected} of {count}");
            assert_ne!(Some(selected), last);
            seen[selected] = true;
            last = Some(selected);
        }
        assert!(seen.iter().all(|seen| *seen), "every entry plays: {seen:?}");
    }
}

#[test]
fn selection_storage_admits_names_and_shuffle_before_publishing() {
    let memory = AudioMemory::default();
    let mut selections = Selections::default();
    for (name, count, limit) in [
        ("new".to_owned(), 4, 0),
        ("x".repeat(4096), 4, 2048),
        ("shuffle".to_owned(), 4096, 2048),
    ] {
        memory.set_limit(Some(AudioMemoryCategory::Dsp), limit).unwrap();
        assert!(matches!(
            selections.prepare(&name, SelectionMode::Shuffle, count, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert!(selections.0.is_empty());
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let mut random = Random::new(42);
    selections.prepare("music", SelectionMode::Shuffle, 4, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained >= 5 + 4 * size_of::<usize>() as u64);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), retained).unwrap();
    for _ in 0..3 {
        let mut cycle = [0; 4];
        for value in &mut cycle {
            *value = selections
                .prepare("music", SelectionMode::Shuffle, 4, &memory)
                .unwrap()
                .choose(SelectionMode::Shuffle, 4, &mut random);
        }
        cycle.sort_unstable();
        assert_eq!(cycle, [0, 1, 2, 3]);
        assert_eq!(memory.usage(None).reserved_bytes, retained);
    }
    drop(selections);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn rejected_shuffle_replacement_preserves_remaining_sequence_and_accounts_peak() {
    let memory = AudioMemory::default();
    let control_memory = AudioMemory::default();
    let mut actual = Selections::default();
    let mut control = Selections::default();
    let mut random = Random::new(123);
    let mut control_random = Random::new(123);
    let first = actual
        .prepare("music", SelectionMode::Shuffle, 4, &memory)
        .unwrap()
        .choose(SelectionMode::Shuffle, 4, &mut random);
    assert_eq!(
        first,
        control
            .prepare("music", SelectionMode::Shuffle, 4, &control_memory)
            .unwrap()
            .choose(SelectionMode::Shuffle, 4, &mut control_random)
    );
    let retained = memory.usage(None).reserved_bytes;
    let old_bytes = 4 * size_of::<usize>() as u64;
    let new_bytes = 8 * size_of::<usize>() as u64;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), retained + new_bytes - old_bytes)
        .unwrap();
    assert!(matches!(
        actual.prepare("music", SelectionMode::Shuffle, 8, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    for _ in 0..7 {
        let selected = actual
            .prepare("music", SelectionMode::Shuffle, 4, &memory)
            .unwrap()
            .choose(SelectionMode::Shuffle, 4, &mut random);
        let expected = control
            .prepare("music", SelectionMode::Shuffle, 4, &control_memory)
            .unwrap()
            .choose(SelectionMode::Shuffle, 4, &mut control_random);
        assert_eq!(selected, expected);
    }
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), retained + new_bytes)
        .unwrap();
    let selected = actual
        .prepare("music", SelectionMode::Shuffle, 8, &memory)
        .unwrap()
        .choose(SelectionMode::Shuffle, 8, &mut random);
    let expected = control
        .prepare("music", SelectionMode::Shuffle, 8, &control_memory)
        .unwrap()
        .choose(SelectionMode::Shuffle, 8, &mut control_random);
    assert_eq!(selected, expected);
    assert_eq!(memory.usage(None).reserved_bytes, retained + new_bytes - old_bytes);
    assert_eq!(memory.usage(None).peak_bytes, retained + new_bytes);
    drop(actual);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
