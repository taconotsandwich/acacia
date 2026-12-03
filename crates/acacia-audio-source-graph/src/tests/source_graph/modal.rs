use super::*;

const RATE: u32 = 48_000;

fn bank(modes: Vec<ModalMode>) -> Box<Modal> {
    let options = ModalOptions {
        modes,
        ..ModalOptions::default()
    };
    Modal::new(&options, RATE, &AudioMemory::default()).unwrap()
}

fn mode(frequency: f32, decay: f32, gain: f32) -> ModalMode {
    ModalMode { frequency, decay, gain }
}

#[test]
fn a_strike_rings_a_decaying_sine_and_mutes_modes_past_the_limit() {
    let mut modal = bank(vec![mode(1_000.0, 1.0, 0.5), mode(30_000.0, 1.0, 0.5)]);
    assert_eq!(modal.sample(1.0), (0.0, false));
    modal.strike(1.0);
    assert!(modal.ringing());
    // Only the 1 kHz mode sounds: it starts from zero, swings at half scale and
    // falls 60 dB a second. The 30 kHz mode is past 0.49 of the rate.
    for frame in 0..RATE / 10 {
        let seconds = f64::from(frame) / f64::from(RATE);
        let expected = 0.5 * (-LN_1000 * seconds).exp() * (TAU * 1_000.0 * seconds).sin();
        let (value, finished) = modal.sample(1.0);
        assert!((f64::from(value) - expected).abs() < 1e-5, "{value} at frame {frame}");
        assert!(!finished);
    }
}

#[test]
fn the_bank_reports_silence_once_when_it_falls_below_minus_120_db() {
    let mut modal = bank(vec![mode(1_000.0, 1.0, 0.5)]);
    modal.strike(1.0);
    let mut finished_at = Vec::new();
    for frame in 0..3 * RATE {
        if modal.sample(1.0).1 {
            finished_at.push(frame);
        }
    }
    // Power 0.25 falls 60 dB of amplitude a second and crosses 1e-12 at 1.9 s.
    assert_eq!(finished_at.len(), 1);
    let seconds = f64::from(finished_at[0]) / f64::from(RATE);
    assert!((seconds - 1.9).abs() < 0.01, "{seconds}");
    assert!(!modal.ringing());
    assert_eq!(modal.sample(1.0), (0.0, false));
}

#[test]
fn a_paused_bank_at_exactly_minus_120_db_still_rings() {
    // Playback rate zero holds every mode still, so its power stays put.
    let edge = SILENT_POWER.sqrt();
    assert_eq!(edge * edge, SILENT_POWER);
    let mut modal = bank(vec![mode(1_000.0, 1.0, 0.5)]);
    modal.restore(&[ModeState { re: edge, im: 0.0 }], true).unwrap();
    assert_eq!(modal.sample(0.0), (0.0, false));
    assert_eq!(modal.states(), [ModeState { re: edge, im: 0.0 }]);
    let below = f64::from_bits(edge.to_bits() - 1);
    modal.restore(&[ModeState { re: below, im: 0.0 }], true).unwrap();
    assert_eq!(modal.sample(0.0), (0.0, true));
    assert!(!modal.ringing());
}
