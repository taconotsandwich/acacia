use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use acacia_core::Entity;
use acacia_events::u64_to_entity;
use acacia_script_rs::script::{ScriptCtx, Update, script};
use acacia_ui_api::{
    UIBindingId, UICollectionFieldId, UICollectionFieldValue, UICollectionId, UICollectionKey, UICommandError,
    UICommandId, UICommandResultValueData, UIDocumentInstanceId, UIValueData,
};
use acacia_ui_script::{UIPresentationCommands, UIPresentationSnapshot, arena_str};

static STAGE: AtomicU32 = AtomicU32::new(0);
static INSTANCE: AtomicU64 = AtomicU64::new(0);

#[script(access(resource_read(UIPresentationSnapshot), resource_write(UIPresentationCommands)))]
#[derive(Default, Clone)]
struct MountedDriver {
    stage: u32,
    instance: Option<UIDocumentInstanceId>,
    pending: Vec<UICommandId>,
    title: Option<Entity>,
    view: Option<Entity>,
    input: Option<Entity>,
    old_item: Option<Entity>,
    new_item: Option<Entity>,
}

fn element(value: UICommandResultValueData) -> Entity {
    match value {
        UICommandResultValueData::Element(value) => u64_to_entity(value),
        other => panic!("expected an element result, got {other:?}"),
    }
}

impl Update for MountedDriver {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.stage == 6 {
            return;
        }
        let snapshot = cx.resource::<UIPresentationSnapshot>().unwrap();
        let answers: Vec<_> = self
            .pending
            .iter()
            .map(|id| {
                let result = snapshot.result(*id).expect("the preceding frame retired the command");
                (result.error.get(), result.value.data().unwrap())
            })
            .collect();
        for (index, (error, _)) in answers.iter().enumerate() {
            let expected = (self.stage == 4 && index == 1).then_some(UICommandError::StaleGeneration);
            assert_eq!(*error, expected, "stage {} command {index}", self.stage);
        }
        match self.stage {
            0 => {
                let Some(document) = snapshot.documents().first() else {
                    return;
                };
                self.instance = Some(document.document_instance);
                INSTANCE.store(document.document_instance.value(), Ordering::SeqCst);
            }
            1 => {
                self.title = Some(element(answers[0].1));
                self.view = Some(element(answers[1].1));
                self.input = Some(element(answers[2].1));
            }
            2 => {
                let title = snapshot.element(self.title.unwrap()).unwrap();
                let UIValueData::Text(text) = title.value.data().unwrap() else {
                    panic!("bound title publishes text");
                };
                assert_eq!(arena_str(snapshot.arena(), text), Some("bound in the plugin"));
                let document = snapshot
                    .documents()
                    .iter()
                    .find(|document| Some(document.document_instance) == self.instance)
                    .unwrap();
                assert_eq!(document.focused, self.input);
            }
            3 => self.old_item = Some(element(answers[0].1)),
            4 => self.new_item = Some(element(answers[2].1)),
            5 => {
                let old = self.old_item.unwrap();
                assert!(snapshot.element(old).is_none());
                let record = snapshot.element(self.new_item.unwrap()).unwrap();
                let UIValueData::Text(text) = record.value.data().unwrap() else {
                    panic!("replacement item publishes text");
                };
                assert_eq!(arena_str(snapshot.arena(), text), Some("written after recycling"));
                let rect = record.rect.get().expect("the full UI plugin laid out the item");
                assert!(rect.width.get() > 0.0 && rect.height.get() > 0.0);
                assert_ne!(old, u64_to_entity(record.element));
            }
            _ => unreachable!(),
        }
        drop(snapshot);
        let mut commands = cx.resource_mut::<UIPresentationCommands>().unwrap();
        let instance = self.instance.unwrap();
        self.pending.clear();
        match self.stage {
            0 => {
                for name in ["title", "view", "input"] {
                    self.pending.push(commands.find_element(instance, name));
                }
            }
            1 => {
                for id in [self.title.unwrap(), self.view.unwrap(), self.input.unwrap()] {
                    commands.declare_access(id);
                }
                let value = commands.text_value("bound in the plugin");
                self.pending
                    .push(commands.set_binding(instance, UIBindingId::from_name("caption"), value));
                let records: Vec<_> = [0, 1]
                    .into_iter()
                    .map(|key| {
                        let value = commands.text_value("original row");
                        commands.record(
                            UICollectionKey::integer(key),
                            &[UICollectionFieldValue {
                                field: UICollectionFieldId::from_name("label"),
                                value,
                            }],
                        )
                    })
                    .collect();
                self.pending
                    .push(commands.replace_collection(instance, UICollectionId::from_name("rows"), &records));
                self.pending.push(commands.focus(self.input.unwrap()));
            }
            2 => {
                self.pending.push(commands.find_collection_item(
                    self.view.unwrap(),
                    UICollectionKey::integer(0),
                    "label",
                ));
            }
            3 => {
                let old = self.old_item.unwrap();
                commands.declare_access(old);
                let value = commands.text_value("replacement row");
                let record = commands.record(
                    UICollectionKey::integer(2),
                    &[UICollectionFieldValue {
                        field: UICollectionFieldId::from_name("label"),
                        value,
                    }],
                );
                self.pending
                    .push(commands.replace_collection(instance, UICollectionId::from_name("rows"), &[record]));
                self.pending.push(commands.set_text(old, "must be refused"));
                self.pending.push(commands.find_collection_item(
                    self.view.unwrap(),
                    UICollectionKey::integer(2),
                    "label",
                ));
            }
            4 => {
                let new = self.new_item.unwrap();
                commands.declare_access(new);
                self.pending.push(commands.set_text(new, "written after recycling"));
            }
            5 => {}
            _ => unreachable!(),
        }
        self.stage += 1;
        STAGE.store(self.stage, Ordering::SeqCst);
    }
}

pub(crate) fn script_ui_plugin_mounted_stage() -> u32 {
    STAGE.load(Ordering::SeqCst)
}

pub(crate) fn script_ui_plugin_mounted_instance() -> u64 {
    INSTANCE.load(Ordering::SeqCst)
}

pub(super) fn reset() {
    STAGE.store(0, Ordering::SeqCst);
    INSTANCE.store(0, Ordering::SeqCst);
}
