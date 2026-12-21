use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use acacia_core::Entity;
use acacia_events::{entity_to_u64, u64_to_entity};
use acacia_script_rs::script::{ScriptCtx, Update, script};
use acacia_ui_api::presentation::{UICollectionField, UICollectionKey, UICollectionRecord, UIValue};
use acacia_ui_api::{UIBindingId, UICollectionId, UIDocumentInstanceId};

static STAGE: AtomicU32 = AtomicU32::new(0);
static INSTANCE: AtomicU64 = AtomicU64::new(0);
static OLD_ITEM: AtomicU64 = AtomicU64::new(0);

#[script]
#[derive(Default, Clone)]
struct MountedDriver {
    stage: u32,
    instance: Option<UIDocumentInstanceId>,
    title: Option<Entity>,
    view: Option<Entity>,
    input: Option<Entity>,
    old_item: Option<Entity>,
    new_item: Option<Entity>,
}

impl Update for MountedDriver {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if self.stage == 4 {
            return;
        }
        let doc = cx.ui_document(cx.entity());
        match self.stage {
            0 => {
                let Some(instance) = doc.document_instance() else {
                    return;
                };
                self.instance = Some(instance);
                INSTANCE.store(instance.value(), Ordering::SeqCst);
                let title = doc.get_element_by_id("title").expect("title element mounted");
                let view = doc.get_element_by_id("view").expect("view element mounted");
                let input = doc.get_element_by_id("input").expect("input element mounted");
                self.title = Some(title.entity());
                self.view = Some(view.entity());
                self.input = Some(input.entity());

                doc.set_binding(
                    UIBindingId::from_name("caption"),
                    UIValue::Text("bound in the plugin".into()),
                )
                .unwrap();
                let records: Vec<_> = [0, 1]
                    .into_iter()
                    .map(|key| {
                        UICollectionRecord::new(
                            UICollectionKey::Integer(key),
                            vec![UICollectionField::new("label", "original row")],
                        )
                    })
                    .collect();
                doc.replace_collection(UICollectionId::from_name("rows"), &records)
                    .unwrap();
                input.focus().unwrap();
            }
            1 => {
                assert_eq!(doc.document_instance(), self.instance);
                let title = doc.get_element(self.title.unwrap()).expect("title remains mounted");
                assert_eq!(title.text_content(), "bound in the plugin");
                assert_eq!(doc.active_element().map(|el| el.entity()), self.input);
                let view = doc.get_element(self.view.unwrap()).expect("view remains mounted");
                let old = doc
                    .find_collection_item(&view, &UICollectionKey::Integer(0), "label")
                    .expect("row 0 materialized");
                assert_eq!(old.text_content(), "original row");
                self.old_item = Some(old.entity());
                OLD_ITEM.store(entity_to_u64(old.entity()), Ordering::SeqCst);

                let record = UICollectionRecord::new(
                    UICollectionKey::Integer(2),
                    vec![UICollectionField::new("label", "replacement row")],
                );
                doc.replace_collection(UICollectionId::from_name("rows"), &[record])
                    .unwrap();
                let _ = old.set_text_content("must be refused");
            }
            2 => {
                assert_eq!(doc.document_instance(), self.instance);
                let old = self.old_item.unwrap();
                assert!(doc.get_element(old).is_none());
                let view = doc.get_element(self.view.unwrap()).expect("view remains mounted");
                let new = doc
                    .find_collection_item(&view, &UICollectionKey::Integer(2), "label")
                    .expect("row 2 materialized");
                assert_eq!(new.text_content(), "replacement row");
                assert_ne!(old, new.entity());
                self.new_item = Some(new.entity());
                new.set_text_content("written after recycling").unwrap();
            }
            3 => {
                assert_eq!(doc.document_instance(), self.instance);
                let old = self.old_item.unwrap();
                assert!(doc.get_element(old).is_none());
                let new = doc.get_element(self.new_item.unwrap()).expect("row 2 remains mounted");
                assert_eq!(new.text_content(), "written after recycling");
                let rect = new.get_bounding_client_rect();
                assert!(rect.width > 0.0 && rect.height > 0.0);
                assert_ne!(old, new.entity());
            }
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

pub(crate) fn script_ui_plugin_mounted_old_item() -> Entity {
    u64_to_entity(OLD_ITEM.load(Ordering::SeqCst))
}

pub(super) fn reset() {
    STAGE.store(0, Ordering::SeqCst);
    INSTANCE.store(0, Ordering::SeqCst);
    OLD_ITEM.store(0, Ordering::SeqCst);
}
