//! The node kinds the Audio Graph domain offers, and the properties they
//! declare.

use std::collections::BTreeMap;

use acacia_graph::{GraphMapValue, GraphValue, NodeKindDescriptor, PropertyDescriptor};

use super::{Keys, choice, count, flag, float, key_ref, node_kind, optional, ports, required};
use crate::{GraphMath, ModalOptions, WindOptions};
use acacia_audio_core::Waveform;
use acacia_audio_voice::voice::granular::GranularOptions;
use acacia_audio_voice::voice::oscillator::OscillatorOptions;

const SIGNALS: [(&str, &str); 5] = [
    (Keys::SIGNAL_FLOAT, "Float"),
    (Keys::SIGNAL_INTEGER, "Integer"),
    (Keys::SIGNAL_BOOLEAN, "Boolean"),
    (Keys::SIGNAL_TRIGGER, "Trigger"),
    (Keys::SIGNAL_AUDIO, "Audio"),
];
const WAVEFORMS: [(&str, &str); 5] = [
    ("acacia.audio.waveform.sine", "Sine"),
    ("acacia.audio.waveform.square", "Square"),
    ("acacia.audio.waveform.sawtooth", "Sawtooth"),
    ("acacia.audio.waveform.triangle", "Triangle"),
    ("acacia.audio.waveform.noise", "Noise"),
];
const ENVELOPES: [(&str, &str); 4] = [
    ("acacia.audio.envelope.hann", "Hann"),
    ("acacia.audio.envelope.triangle", "Triangle"),
    ("acacia.audio.envelope.sine", "Sine"),
    ("acacia.audio.envelope.trapezoid", "Trapezoid"),
];
const MATERIALS: [(&str, &str); 4] = [
    ("acacia.audio.material.metal", "Metal"),
    ("acacia.audio.material.wood", "Wood"),
    ("acacia.audio.material.glass", "Glass"),
    ("acacia.audio.material.stone", "Stone"),
];
const MATH_OPERATIONS: [(&str, &str); 6] = [
    ("acacia.audio.math.add", "Add"),
    ("acacia.audio.math.subtract", "Subtract"),
    ("acacia.audio.math.multiply", "Multiply"),
    ("acacia.audio.math.divide", "Divide"),
    ("acacia.audio.math.minimum", "Minimum"),
    ("acacia.audio.math.maximum", "Maximum"),
];

/// The properties that shape a signal: which one, and its channels when it is
/// audio. A runtime `GraphSignal` holds both.
fn signal_properties() -> Vec<PropertyDescriptor> {
    vec![
        choice("signal", "Signal", &SIGNALS, Keys::SIGNAL_FLOAT),
        optional("channels", "Channels", Keys::TYPE_INTEGER, None),
    ]
}

fn oscillator_properties() -> Vec<PropertyDescriptor> {
    let defaults = OscillatorOptions::default();
    let waveform = match defaults.waveform {
        Waveform::Sine => WAVEFORMS[0].0,
        Waveform::Square => WAVEFORMS[1].0,
        Waveform::Sawtooth => WAVEFORMS[2].0,
        Waveform::Triangle => WAVEFORMS[3].0,
        Waveform::Noise => WAVEFORMS[4].0,
    };
    vec![
        choice("options.waveform", "Waveform", &WAVEFORMS, waveform),
        optional(
            "options.frequency",
            "Frequency",
            Keys::TYPE_FLOAT,
            Some(GraphValue::F64(defaults.frequency)),
        ),
        optional(
            "options.noise_seed",
            "Noise Seed",
            Keys::TYPE_INTEGER,
            count(u64::from(defaults.noise_seed)),
        ),
    ]
}

fn granular_properties() -> Vec<PropertyDescriptor> {
    let defaults = GranularOptions::default();
    let mut properties = vec![
        required("clip", "Clip", Keys::TYPE_ASSET, None),
        optional(
            "options.max_grains",
            "Max Grains",
            Keys::TYPE_INTEGER,
            count(u64::from(defaults.max_grains)),
        ),
    ];
    properties.extend(
        [
            (
                "grains_per_second",
                "Grains Per Second",
                defaults.grains_per_second,
            ),
            ("grain_seconds", "Grain Seconds", defaults.grain_seconds),
            (
                "duration_spread",
                "Duration Spread",
                defaults.duration_spread,
            ),
            (
                "position_spread_seconds",
                "Position Spread",
                defaults.position_spread_seconds,
            ),
            ("grain_pitch", "Grain Pitch", defaults.grain_pitch),
            (
                "pitch_spread_semitones",
                "Pitch Spread",
                defaults.pitch_spread_semitones,
            ),
            ("pan", "Pan", defaults.pan),
            ("pan_spread", "Pan Spread", defaults.pan_spread),
            ("volume", "Volume", defaults.volume),
            ("volume_spread", "Volume Spread", defaults.volume_spread),
            ("probability", "Probability", defaults.probability),
            ("playback_rate", "Playback Rate", defaults.playback_rate),
        ]
        .map(|(field, name, value)| {
            optional(
                &format!("options.{field}"),
                name,
                Keys::TYPE_FLOAT,
                float(value),
            )
        }),
    );
    properties.extend([
        optional(
            "options.looping",
            "Looping",
            Keys::TYPE_BOOLEAN,
            flag(defaults.looping),
        ),
        choice("options.envelope", "Envelope", &ENVELOPES, ENVELOPES[0].0),
        optional(
            "options.seed",
            "Seed",
            Keys::TYPE_INTEGER,
            count(u64::from(defaults.seed)),
        ),
        optional("autoplay", "Autoplay", Keys::TYPE_BOOLEAN, flag(true)),
    ]);
    properties
}

fn wind_properties() -> Vec<PropertyDescriptor> {
    let defaults = WindOptions::default();
    let mut properties = vec![optional(
        "options.seed",
        "Seed",
        Keys::TYPE_INTEGER,
        count(u64::from(defaults.seed)),
    )];
    properties.extend(
        [
            ("speed", "Speed", defaults.speed),
            ("intensity", "Intensity", defaults.intensity),
            ("low_hz", "Low Frequency", defaults.low_hz),
            ("high_hz", "High Frequency", defaults.high_hz),
            ("q", "Q", defaults.q),
            ("turbulence", "Turbulence", defaults.turbulence),
        ]
        .map(|(field, name, value)| {
            optional(
                &format!("options.{field}"),
                name,
                Keys::TYPE_FLOAT,
                float(value),
            )
        }),
    );
    properties
}

/// A list of `options.modes` tables, each holding `frequency`, `decay` and
/// `gain`, replaces the material when it has any.
fn modal_properties() -> Vec<PropertyDescriptor> {
    let defaults = ModalOptions::default();
    vec![
        choice("options.material", "Material", &MATERIALS, MATERIALS[0].0),
        optional(
            "options.fundamental_hz",
            "Fundamental",
            Keys::TYPE_FLOAT,
            float(defaults.fundamental_hz),
        ),
        optional("options.modes", "Modes", Keys::TYPE_MODES, None),
    ]
}

/// The effect a new node holds: unity gain. An effect property is a table in
/// the runtime `EffectPreset` form, with any impulse response an asset value.
fn default_effect() -> GraphValue {
    let table = |values: BTreeMap<String, GraphValue>| {
        GraphValue::Map(GraphMapValue {
            value_type: key_ref(Keys::TYPE_EFFECT),
            values,
        })
    };
    table(BTreeMap::from([(
        "effect".to_string(),
        table(BTreeMap::from([(
            "type".to_string(),
            GraphValue::String("Gain".to_string()),
        )])),
    )]))
}
test_access! {

/// Every node kind but the interface's two come from the runtime's node enum;
/// the pins are `SourceGraphNodeKind::input_pins` and `output_pins`.
pub(super) fn node_kinds() -> Vec<NodeKindDescriptor> {
    let name = || {
        required(
            "name",
            "Name",
            Keys::TYPE_STRING,
            Some(GraphValue::String("value".to_string())),
        )
    };
    let channels = || required("channels", "Channels", Keys::TYPE_INTEGER, count(1));
    let inputs = || required("inputs", "Inputs", Keys::TYPE_INTEGER, count(2));
    vec![
        node_kind(
            "input",
            "Input",
            "Interface",
            ports("input").output("out", "Value", Keys::TYPE_FLOAT),
            {
                let mut properties = vec![name()];
                properties.extend(signal_properties());
                properties.push(optional("default", "Default", Keys::TYPE_FLOAT, None));
                properties
            },
        ),
        node_kind(
            Keys::OUTPUT_KIND,
            "Output",
            "Interface",
            ports(Keys::OUTPUT_KIND).required(Keys::OUTPUT_PIN, "Source", Keys::TYPE_AUDIO),
            vec![required(
                "name",
                "Name",
                Keys::TYPE_STRING,
                Some(GraphValue::String("audio".to_string())),
            )],
        ),
        node_kind(
            "constant",
            "Constant",
            "Values",
            ports("constant").output("out", "Value", Keys::TYPE_FLOAT),
            vec![required("value", "Value", Keys::TYPE_FLOAT, float(0.0))],
        ),
        node_kind(
            "oscillator",
            "Oscillator",
            "Sources",
            ports("oscillator")
                .optional("frequency", "Frequency", Keys::TYPE_FLOAT)
                .optional("reset", "Reset", Keys::TYPE_TRIGGER)
                .output("audio", "Audio", Keys::TYPE_AUDIO)
                .output("value", "Value", Keys::TYPE_FLOAT),
            oscillator_properties(),
        ),
        node_kind(
            "wind",
            "Wind",
            "Sources",
            ports("wind")
                .optional("speed", "Speed", Keys::TYPE_FLOAT)
                .optional("intensity", "Intensity", Keys::TYPE_FLOAT)
                .output("audio", "Audio", Keys::TYPE_AUDIO),
            wind_properties(),
        ),
        node_kind(
            "modal",
            "Modal Impact",
            "Sources",
            ports("modal")
                .required("strike", "Strike", Keys::TYPE_TRIGGER)
                .optional("velocity", "Velocity", Keys::TYPE_FLOAT)
                .output("audio", "Audio", Keys::TYPE_AUDIO)
                .output("finished", "Finished", Keys::TYPE_TRIGGER),
            modal_properties(),
        ),
        node_kind(
            "clip",
            "Clip",
            "Sources",
            ports("clip")
                .optional("play", "Play", Keys::TYPE_TRIGGER)
                .optional("stop", "Stop", Keys::TYPE_TRIGGER)
                .optional("rate", "Rate", Keys::TYPE_FLOAT)
                .output("audio", "Audio", Keys::TYPE_AUDIO)
                .output("finished", "Finished", Keys::TYPE_TRIGGER),
            vec![
                required("clip", "Clip", Keys::TYPE_ASSET, None),
                channels(),
                optional("looping", "Looping", Keys::TYPE_BOOLEAN, flag(false)),
                optional("autoplay", "Autoplay", Keys::TYPE_BOOLEAN, flag(true)),
            ],
        ),
        node_kind(
            "granular",
            "Granular",
            "Sources",
            ports("granular")
                .optional("play", "Play", Keys::TYPE_TRIGGER)
                .optional("key_off", "Key Off", Keys::TYPE_TRIGGER)
                .optional("position", "Position", Keys::TYPE_FLOAT)
                .optional("playback_rate", "Playback Rate", Keys::TYPE_FLOAT)
                .optional("density", "Density", Keys::TYPE_FLOAT)
                .output("audio", "Audio", Keys::TYPE_AUDIO)
                .output("finished", "Finished", Keys::TYPE_TRIGGER),
            granular_properties(),
        ),
        node_kind(
            "effect",
            "Effect",
            "Processing",
            ports("effect")
                .required("audio", "Audio", Keys::TYPE_AUDIO)
                .output("audio", "Audio", Keys::TYPE_AUDIO),
            vec![
                required(
                    "effect",
                    "Effect",
                    Keys::TYPE_EFFECT,
                    Some(default_effect()),
                ),
                channels(),
            ],
        ),
        node_kind(
            "gain",
            "Gain",
            "Processing",
            ports("gain")
                .required("audio", "Audio", Keys::TYPE_AUDIO)
                .optional("gain", "Gain", Keys::TYPE_FLOAT)
                .output("audio", "Audio", Keys::TYPE_AUDIO),
            vec![
                channels(),
                required("gain", "Gain", Keys::TYPE_FLOAT, float(1.0)),
            ],
        ),
        node_kind(
            "mix",
            "Mix",
            "Processing",
            ports("mix")
                .dynamic("in_0", "In 0", Keys::TYPE_AUDIO)
                .dynamic("in_1", "In 1", Keys::TYPE_AUDIO)
                .output("audio", "Audio", Keys::TYPE_AUDIO),
            vec![channels(), inputs()],
        ),
        node_kind(
            "math",
            "Math",
            "Values",
            ports("math")
                .required("a", "A", Keys::TYPE_FLOAT)
                .required("b", "B", Keys::TYPE_FLOAT)
                .output("out", "Result", Keys::TYPE_FLOAT),
            vec![choice(
                "operation",
                "Operation",
                &MATH_OPERATIONS,
                math_key(GraphMath::Add),
            )],
        ),
        node_kind(
            "greater",
            "Greater",
            "Values",
            ports("greater")
                .required("a", "A", Keys::TYPE_FLOAT)
                .required("b", "B", Keys::TYPE_FLOAT)
                .output("out", "Result", Keys::TYPE_BOOLEAN),
            Vec::new(),
        ),
        node_kind(
            "select",
            "Select",
            "Values",
            ports("select")
                .required("condition", "Condition", Keys::TYPE_BOOLEAN)
                .required("a", "A", Keys::TYPE_FLOAT)
                .required("b", "B", Keys::TYPE_FLOAT)
                .output("out", "Result", Keys::TYPE_FLOAT),
            signal_properties(),
        ),
        node_kind(
            "delay",
            "Delay",
            "Processing",
            ports("delay")
                .required("in", "In", Keys::TYPE_FLOAT)
                .output("out", "Out", Keys::TYPE_FLOAT),
            {
                let mut properties = signal_properties();
                properties.push(required("frames", "Frames", Keys::TYPE_INTEGER, count(1)));
                properties
            },
        ),
        node_kind(
            "on_start",
            "On Start",
            "Triggers",
            ports("on_start").output("out", "Trigger", Keys::TYPE_TRIGGER),
            Vec::new(),
        ),
        node_kind(
            "interval",
            "Interval",
            "Triggers",
            ports("interval")
                .optional("enabled", "Enabled", Keys::TYPE_BOOLEAN)
                .optional("reset", "Reset", Keys::TYPE_TRIGGER)
                .output("out", "Trigger", Keys::TYPE_TRIGGER),
            vec![required("seconds", "Seconds", Keys::TYPE_FLOAT, float(1.0))],
        ),
        node_kind(
            "trigger_merge",
            "Trigger Merge",
            "Triggers",
            ports("trigger_merge")
                .dynamic("in_0", "In 0", Keys::TYPE_TRIGGER)
                .dynamic("in_1", "In 1", Keys::TYPE_TRIGGER)
                .output("out", "Trigger", Keys::TYPE_TRIGGER),
            vec![inputs()],
        ),
        node_kind(
            "trigger_gate",
            "Trigger Gate",
            "Triggers",
            ports("trigger_gate")
                .required("trigger", "Trigger", Keys::TYPE_TRIGGER)
                .required("enabled", "Enabled", Keys::TYPE_BOOLEAN)
                .output("out", "Trigger", Keys::TYPE_TRIGGER),
            Vec::new(),
        ),
        node_kind(
            "sample_hold",
            "Sample and Hold",
            "Values",
            ports("sample_hold")
                .required("value", "Value", Keys::TYPE_FLOAT)
                .required("trigger", "Trigger", Keys::TYPE_TRIGGER)
                .output("out", "Value", Keys::TYPE_FLOAT),
            vec![required("initial", "Initial", Keys::TYPE_FLOAT, float(0.0))],
        ),
    ]
}
}

fn math_key(operation: GraphMath) -> &'static str {
    MATH_OPERATIONS[operation as usize].0
}
