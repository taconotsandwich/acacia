use acacia_audio_mixer_control::control::custom_effect_workload::{
    graph_resets, mix_and_effect_costs,
};
use acacia_benchmark_support::{record_measurement, set_case};

fn main() {
    let costs = mix_and_effect_costs(true);
    let graph_peak = graph_resets(true);
    for (case, microseconds) in [
        (
            "audio.custom-effect.effect-average",
            costs.effect.avg_micros,
        ),
        (
            "audio.custom-effect.effect-maximum",
            costs.effect.max_micros,
        ),
        (
            "audio.custom-effect.bypassed-average",
            costs.bypassed.avg_micros,
        ),
        (
            "audio.custom-effect.bypass-shortfall",
            costs
                .bypassed
                .avg_micros
                .saturating_add(1)
                .saturating_sub(costs.effect.avg_micros),
        ),
        (
            "audio.custom-effect.bypass-peak-change",
            costs.bypassed.max_micros.abs_diff(costs.effect.max_micros),
        ),
        ("audio.custom-effect.graph-reset-peak", graph_peak),
    ] {
        set_case(case);
        record_measurement("nanoseconds", microseconds as f64 * 1_000.0);
    }
}
