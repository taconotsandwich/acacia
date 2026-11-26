use super::*;

#[test]
fn phase_reduction_keeps_synthesis_angles_and_snapshot_bounds() {
    for index in -32768..=32768 {
        let phase = index as f64 * std::f64::consts::PI / 7.0;
        let reduced = wrap(phase);
        assert!((-std::f64::consts::PI..=std::f64::consts::PI).contains(&reduced));
        assert!((phase.sin() - reduced.sin()).abs() < 1e-10);
        assert!((phase.cos() - reduced.cos()).abs() < 1e-10);
    }
}
