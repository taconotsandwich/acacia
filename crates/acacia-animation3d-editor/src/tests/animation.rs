use acacia_editor_rs::EditorPluginSession;
use acacia_graph::GraphSchema;
use acacia_script_host::{editor::EDITOR_DECLARATIONS, editor::EditorDeclarationKind, editor::EditorGraphSchema};

#[test]
fn the_package_editor_declares_the_animation_graph_domain() {
    assert!(EDITOR_DECLARATIONS.iter().any(|entry| {
        entry.plugin == "acacia_animation3d_editor"
            && entry.kind
                == EditorDeclarationKind::GraphSchema(EditorGraphSchema {
                    domain: "acacia.animation3d",
                })
    }));
    let session = EditorPluginSession::new(|_, _| Err("no host".into()));

    let reply = session.call("graphSchemas", &serde_json::Value::Null).unwrap();

    assert_eq!(reply["failures"], serde_json::json!([]));
    let schemas: Vec<GraphSchema> = serde_json::from_value(reply["schemas"].clone()).unwrap();
    assert!(
        schemas
            .iter()
            .any(|schema| schema.domain.key.as_str() == "acacia.animation3d" && !schema.nodes.is_empty())
    );
}

mod choices {
    use std::path::{Path, PathBuf};

    use acacia_animation_core::SlotReplacement;
    use acacia_animation3d::clip_source::AnimationClipSource;
    use acacia_animation3d::graph::authoring::{
        ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema,
        animation_graph_domain,
    };
    use acacia_animation3d::montage::{
        BlendParams, MontageDescriptor, MontageEventDescriptor, MontageInterruption, MontageSectionDescriptor,
        MontageSource,
    };
    use acacia_core::AssetId;
    use acacia_core::VariableScope;
    use acacia_core::playback::PlaybackStop;
    use acacia_curve::Ease;
    use acacia_editor_rs::EditorPluginSession;
    use acacia_graph::{
        GraphDocument, GraphId, GraphSchemaProvider, GraphSourceDocument, GraphValue, GraphVariable, OpaqueTable,
        VariableId, descriptor,
    };
    use serde_json::{Value, json};

    fn variable(name: &str, data_type: &str, order: i32) -> GraphVariable {
        GraphVariable {
            id: VariableId::new(),
            name: name.to_string(),
            data_type: descriptor(data_type).unwrap(),
            scope: VariableScope::Input,
            default_value: None,
            order,
            extensions: OpaqueTable::new(),
        }
    }

    fn write_graph(directory: &Path) -> PathBuf {
        let mut graph = GraphDocument::new(GraphId::new(), animation_graph_domain(), ANIMATION_GRAPH_DOMAIN_VERSION);
        graph.variables = vec![
            variable("speed", Keys::TYPE_FLOAT, 0),
            variable("grounded", Keys::TYPE_BOOL, 1),
        ];
        let schema = AnimationGraphSchema::new().schema();
        let kind = schema
            .node_kind(&descriptor(Keys::NODE_MONTAGE_SLOT).unwrap().key)
            .unwrap();
        let mut slot = kind.instantiate([0.0, 0.0], None).unwrap();
        slot.properties.insert(
            descriptor(Keys::PROPERTY_SLOT_NAME).unwrap().key,
            GraphValue::String("Face".to_string()),
        );
        graph.nodes.push(slot);
        let source = GraphSourceDocument::from_graph(graph).unwrap();
        let path = directory.join("locomotion.acaciadata");
        std::fs::write(&path, source.source_bytes()).unwrap();
        path
    }

    fn write_montage(directory: &Path) -> PathBuf {
        let blend = BlendParams {
            duration: 0.1,
            curve: Ease::Linear,
        };
        let montage = MontageSource::new(MontageDescriptor {
            slot: "UpperBody".to_string(),
            root_motion: false,
            blend_in: blend,
            blend_out: blend,
            blend_out_trigger: 0.1,
            interruption: MontageInterruption {
                replacement: SlotReplacement::Cut,
                on_owner_exit: PlaybackStop::Immediate,
            },
            sections: vec![MontageSectionDescriptor {
                name: "Swing".to_string(),
                clip: AnimationClipSource::from(AssetId::new()),
                clip_start: 0.0,
                clip_end: 1.0,
                next_section: None,
                speed: 1.0,
                events: vec![
                    MontageEventDescriptor {
                        name: "hit".to_string(),
                        start: 0.5,
                        end: 0.5,
                    },
                    MontageEventDescriptor {
                        name: "hit".to_string(),
                        start: 0.75,
                        end: 0.75,
                    },
                ],
            }],
        });
        let path = directory.join("attack.acaciadata");
        std::fs::write(&path, toml::to_string(&montage).unwrap()).unwrap();
        path
    }

    fn ask(
        source: &str,
        filter: Option<&str>,
        files: &[&Path],
    ) -> Result<Vec<String>, acacia_editor_rs::EditorSessionError> {
        let session = EditorPluginSession::new(|_, _| Err("no host".into()));
        let reply = session.call(
            "graphPropertyChoices",
            &json!({
                "domain": "acacia.animation3d",
                "source": source,
                "filter": filter,
                "files": files,
            }),
        )?;
        let Value::Array(choices) = reply else {
            panic!("the choices are a list: {reply}");
        };
        Ok(choices
            .iter()
            .map(|choice| choice["value"].as_str().unwrap().to_string())
            .collect())
    }

    #[test]
    fn a_graph_file_offers_its_parameters_by_type_and_a_montage_none() {
        let directory = tempfile::tempdir().unwrap();
        let graph = write_graph(directory.path());
        let montage = write_montage(directory.path());

        assert_eq!(
            ask("parameters", Some("float"), &[&graph, &montage]).unwrap(),
            ["speed"]
        );
        assert_eq!(ask("parameters", Some("bool"), &[&graph]).unwrap(), ["grounded"]);
        assert_eq!(ask("parameters", None, &[&montage]).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_montage_file_offers_its_slot_and_its_event_names_once_each() {
        let directory = tempfile::tempdir().unwrap();
        let graph = write_graph(directory.path());
        let montage = write_montage(directory.path());

        assert_eq!(ask("slots", None, &[&montage]).unwrap(), ["UpperBody"]);
        assert_eq!(ask("tags", None, &[&montage]).unwrap(), ["hit"]);
        // A task reading from both sees each source's answer, in field order.
        assert_eq!(ask("slots", None, &[&graph, &montage]).unwrap(), ["Face", "UpperBody"]);
    }

    #[test]
    fn a_file_that_cannot_answer_says_which_and_why() {
        let directory = tempfile::tempdir().unwrap();
        let absent = directory.path().join("absent.acaciadata");
        let binary = directory.path().join("model.glb");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();

        for file in [&absent, &binary] {
            let error = ask("slots", None, &[file]).unwrap_err();
            let acacia_editor_rs::EditorSessionError::Callback(source) = error else {
                panic!("expected callback failure, got {error:?}");
            };
            let message = source.to_string();
            assert!(message.contains(&*file.to_string_lossy()), "{message}");
        }
    }
}
