use std::collections::BTreeMap;

use acacia_audio::{
    GraphPin, GraphSignal, GraphValue, SourceGraphDefinition, SourceGraphNodeKind as Kind,
};

use acacia_audio_ffi::*;

fn encode(value: &impl serde::Serialize) -> Vec<u8> {
    acacia_binary::binary_value::encode(&acacia_binary::to_value(value).unwrap()).unwrap()
}

#[test]
fn composition_ffi_returns_the_native_graph_without_partial_writes() {
    #[derive(serde::Serialize)]
    struct Request {
        definition: SourceGraphDefinition,
        subgraph: SourceGraphDefinition,
        namespace: String,
        bindings: BTreeMap<String, GraphPin>,
    }
    let mut definition = SourceGraphDefinition::default();
    definition.node(
        10,
        Kind::Oscillator {
            options: Default::default(),
        },
    );
    let mut subgraph = SourceGraphDefinition::default();
    subgraph
        .node(
            1,
            Kind::Input {
                name: "in".into(),
                signal: GraphSignal::Audio { channels: 1 },
                default: None,
            },
        )
        .node(
            2,
            Kind::Gain {
                channels: 1,
                gain: 0.5,
            },
        )
        .connect(GraphPin::new(1, "out"), GraphPin::new(2, "audio"))
        .output("audio", GraphPin::new(2, "audio"));
    let bindings = BTreeMap::from([("in".into(), GraphPin::new(10, "audio"))]);
    let mut expected = definition.clone();
    expected
        .compose("copy", &subgraph, &bindings, &BTreeMap::new())
        .unwrap();
    let request = encode(&Request {
        definition,
        subgraph,
        namespace: "copy".into(),
        bindings,
    });
    // SAFETY: the request is live for its length, the output buffer for the
    // capacity passed with it, and the null data pointer and zero length are
    // rejections under test.
    unsafe {
        let count = acacia_audio_source_graph_compose(
            request.as_ptr(),
            request.len() as u32,
            std::ptr::null_mut(),
            0,
        );
        assert!(count > 0);
        let mut output = vec![0xcc; count as usize];
        assert_eq!(
            acacia_audio_source_graph_compose(
                request.as_ptr(),
                request.len() as u32,
                output.as_mut_ptr(),
                count as u32 - 1
            ),
            count
        );
        assert!(output.iter().all(|&byte| byte == 0xcc));
        assert_eq!(
            acacia_audio_source_graph_compose(
                request.as_ptr(),
                request.len() as u32,
                output.as_mut_ptr(),
                count as u32
            ),
            count
        );
        let value = acacia_binary::binary_value::decode(&output).unwrap();
        let acacia_binary::Value::Table(mut table) = value else {
            panic!("result table")
        };
        let actual: SourceGraphDefinition =
            acacia_binary::from_value(table.remove("definition").unwrap()).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(
            acacia_audio_source_graph_compose(
                std::ptr::null(),
                1,
                output.as_mut_ptr(),
                count as u32
            ),
            -1
        );
        assert_eq!(
            acacia_audio_source_graph_compose(
                request.as_ptr(),
                0,
                output.as_mut_ptr(),
                count as u32
            ),
            -1
        );
    }
}

#[test]
fn preset_ffi_copies_typed_defaults_and_rejects_wrong_types() {
    #[derive(serde::Serialize)]
    struct Request {
        definition: SourceGraphDefinition,
        preset: BTreeMap<String, GraphValue>,
    }
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            Kind::Input {
                name: "value".into(),
                signal: GraphSignal::Integer,
                default: None,
            },
        )
        .output("value", GraphPin::new(1, "out"));
    for value in [GraphValue::Integer(42), GraphValue::Float(42.0)] {
        let preset = BTreeMap::from([("value".into(), value)]);
        let request = encode(&Request {
            definition: definition.clone(),
            preset: preset.clone(),
        });
        let mut output = [0xcc; 4096];
        // SAFETY: the request is live for its length and the output buffer
        // for its capacity.
        let count = unsafe {
            acacia_audio_source_graph_preset(
                request.as_ptr(),
                request.len() as u32,
                output.as_mut_ptr(),
                output.len() as u32,
            )
        };
        if matches!(value, GraphValue::Integer(_)) {
            assert!(count > 0);
            assert_eq!(
                SourceGraphDefinition::from_runtime_bytes(&output[..count as usize]).unwrap(),
                definition.with_preset(&preset).unwrap()
            );
        } else {
            assert_eq!(count, -1);
            assert!(output.iter().all(|&byte| byte == 0xcc));
        }
    }
}
