use super::*;

#[test]
fn command_capture_group_checkpoint_restores_initial_state_before_later_outcome() {
    use RecordedGroupGate::*;
    for (initial, outcome) in [
        (Waiting, Waiting),
        (
            Waiting,
            Started {
                dsp_sample: 5,
                render_frame: 21,
            },
        ),
        (
            Waiting,
            Cancelled {
                render_frame: Some(21),
            },
        ),
        (
            Waiting,
            Rejected {
                render_frame: Some(21),
            },
        ),
        (
            Started {
                dsp_sample: 5,
                render_frame: 11,
            },
            Started {
                dsp_sample: 5,
                render_frame: 11,
            },
        ),
        (
            Cancelled { render_frame: None },
            Cancelled {
                render_frame: Some(21),
            },
        ),
        (
            Rejected { render_frame: None },
            Rejected {
                render_frame: Some(21),
            },
        ),
        (
            Cancelled {
                render_frame: Some(11),
            },
            Cancelled {
                render_frame: Some(11),
            },
        ),
        (
            Rejected {
                render_frame: Some(11),
            },
            Rejected {
                render_frame: Some(11),
            },
        ),
    ] {
        let restored = GroupStart::from_checkpoint(
            initial,
            outcome,
            17,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        assert_eq!(restored.recorded(), initial);
        restored.before_frame(21);
        restored.prepare(9, 21);
        assert_eq!(restored.recorded(), outcome);
    }
}

#[test]
fn command_capture_group_checkpoint_rejects_reversed_or_changed_terminal_states() {
    use RecordedGroupGate::*;
    for (initial, outcome) in [
        (
            Waiting,
            Started {
                dsp_sample: 5,
                render_frame: 11,
            },
        ),
        (
            Waiting,
            Cancelled {
                render_frame: Some(11),
            },
        ),
        (
            Started {
                dsp_sample: 5,
                render_frame: 11,
            },
            Waiting,
        ),
        (
            Started {
                dsp_sample: 5,
                render_frame: 11,
            },
            Started {
                dsp_sample: 6,
                render_frame: 11,
            },
        ),
        (
            Started {
                dsp_sample: 5,
                render_frame: 21,
            },
            Started {
                dsp_sample: 5,
                render_frame: 21,
            },
        ),
        (
            Cancelled { render_frame: None },
            Rejected { render_frame: None },
        ),
        (
            Rejected { render_frame: None },
            Cancelled { render_frame: None },
        ),
        (
            Cancelled {
                render_frame: Some(11),
            },
            Cancelled { render_frame: None },
        ),
        (
            Rejected {
                render_frame: Some(11),
            },
            Rejected {
                render_frame: Some(21),
            },
        ),
        (
            Cancelled { render_frame: None },
            Cancelled {
                render_frame: Some(11),
            },
        ),
    ] {
        assert!(
            GroupStart::from_checkpoint(
                initial,
                outcome,
                17,
                &acacia_audio_core::AudioMemory::default()
            )
            .is_err()
        );
    }
}
