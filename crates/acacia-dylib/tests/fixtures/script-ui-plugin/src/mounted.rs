use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use acacia_script_rs::{script, ScriptCtx, Update};
use acacia_ui::script::{arena_str, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiBindingId, UiCollectionFieldId, UiCollectionFieldValue, UiCollectionId, UiCollectionKey,
    UiCommandError, UiCommandId, UiCommandResultValueData, UiDocumentInstanceId, UiElementId,
    UiValueData,
};

static STAGE: AtomicU32 = AtomicU32::new(0);
static INSTANCE: AtomicU64 = AtomicU64::new(0);

#[script(access(
    resource_read(UiPresentationSnapshot),
    resource_write(UiPresentationCommands)
))]
#[derive(Default, Clone)]
struct MountedDriver {
    stage: u32,
    instance: Option<UiDocumentInstanceId>,
    pending: Vec<UiCommandId>,
    title: Option<UiElementId>,
    view: Option<UiElementId>,
    input: Option<UiElementId>,
    old_item: Option<UiElementId>,
    new_item: Option<UiElementId>,
}

fn element(value: UiCommandResultValueData) -> UiElementId {
    match value {
        UiCommandResultValueData::Element(value) => value,
        other => panic!("expected an element result, got {other:?}"),
    }
}

impl Update for MountedDriver {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.stage == 6 {
            return;
        }
        let snapshot = cx.resource::<UiPresentationSnapshot>().unwrap();
        let answers: Vec<_> = self
            .pending
            .iter()
            .map(|id| {
                let result = snapshot
                    .result(*id)
                    .expect("the preceding frame retired the command");
                (result.error.get(), result.value.data().unwrap())
            })
            .collect();
        for (index, (error, _)) in answers.iter().enumerate() {
            let expected =
                (self.stage == 4 && index == 1).then_some(UiCommandError::StaleGeneration);
            assert_eq!(*error, expected, "stage {} command {index}", self.stage);
        }
        match self.stage {
            0 => {
                let Some(document) = snapshot.documents().first() else {
                    return;
                };
                self.instance = Some(document.document_instance);
                INSTANCE.store(document.document_instance.get(), Ordering::SeqCst);
            }
            1 => {
                self.title = Some(element(answers[0].1));
                self.view = Some(element(answers[1].1));
                self.input = Some(element(answers[2].1));
            }
            2 => {
                let title = snapshot.element(self.title.unwrap()).unwrap();
                let UiValueData::Text(text) = title.value.data().unwrap() else {
                    panic!("bound title publishes text");
                };
                assert_eq!(
                    arena_str(snapshot.arena(), text),
                    Some("bound in the plugin")
                );
                let document = snapshot
                    .documents()
                    .iter()
                    .find(|document| Some(document.document_instance) == self.instance)
                    .unwrap();
                assert_eq!(document.focused.get(), self.input);
            }
            3 => self.old_item = Some(element(answers[0].1)),
            4 => self.new_item = Some(element(answers[2].1)),
            5 => {
                let old = self.old_item.unwrap();
                assert!(snapshot.element(old).is_none());
                let record = snapshot.element(self.new_item.unwrap()).unwrap();
                let UiValueData::Text(text) = record.value.data().unwrap() else {
                    panic!("replacement item publishes text");
                };
                assert_eq!(
                    arena_str(snapshot.arena(), text),
                    Some("written after recycling")
                );
                let rect = record
                    .rect
                    .get()
                    .expect("the full UI plugin laid out the item");
                assert!(rect.width.get() > 0.0 && rect.height.get() > 0.0);
                assert_ne!(old, record.element);
            }
            _ => unreachable!(),
        }
        let commands = cx.resource_mut::<UiPresentationCommands>().unwrap();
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
                self.pending.push(commands.set_binding(
                    instance,
                    UiBindingId::from_name("caption"),
                    value,
                ));
                let records: Vec<_> = [0, 1]
                    .into_iter()
                    .map(|key| {
                        let value = commands.text_value("original row");
                        commands.record(
                            UiCollectionKey::integer(key),
                            &[UiCollectionFieldValue {
                                field: UiCollectionFieldId::from_name("label"),
                                value,
                            }],
                        )
                    })
                    .collect();
                self.pending.push(commands.replace_collection(
                    instance,
                    UiCollectionId::from_name("rows"),
                    &records,
                ));
                self.pending.push(commands.focus(self.input.unwrap()));
            }
            2 => {
                self.pending.push(commands.find_collection_item(
                    self.view.unwrap(),
                    UiCollectionKey::integer(0),
                    "label",
                ));
            }
            3 => {
                let old = self.old_item.unwrap();
                commands.declare_access(old);
                let value = commands.text_value("replacement row");
                let record = commands.record(
                    UiCollectionKey::integer(2),
                    &[UiCollectionFieldValue {
                        field: UiCollectionFieldId::from_name("label"),
                        value,
                    }],
                );
                self.pending.push(commands.replace_collection(
                    instance,
                    UiCollectionId::from_name("rows"),
                    &[record],
                ));
                self.pending.push(commands.set_text(old, "must be refused"));
                self.pending.push(commands.find_collection_item(
                    self.view.unwrap(),
                    UiCollectionKey::integer(2),
                    "label",
                ));
            }
            4 => {
                let new = self.new_item.unwrap();
                commands.declare_access(new);
                self.pending
                    .push(commands.set_text(new, "written after recycling"));
            }
            5 => {}
            _ => unreachable!(),
        }
        self.stage += 1;
        STAGE.store(self.stage, Ordering::SeqCst);
    }
}

#[no_mangle]
pub extern "C" fn script_ui_plugin_mounted_stage() -> u32 {
    STAGE.load(Ordering::SeqCst)
}

#[no_mangle]
pub extern "C" fn script_ui_plugin_mounted_instance() -> u64 {
    INSTANCE.load(Ordering::SeqCst)
}

pub(super) fn reset() {
    STAGE.store(0, Ordering::SeqCst);
    INSTANCE.store(0, Ordering::SeqCst);
}
