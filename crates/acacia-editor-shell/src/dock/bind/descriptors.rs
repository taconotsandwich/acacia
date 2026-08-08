use acacia_editor::panels::{self, PanelRole};
use slint::SharedString;

use super::{DockState, WindowMenuEntry};
use crate::dock::registry::{self, Region};

#[derive(Clone, Copy)]
pub(super) struct PanelDescriptorView<'a> {
    pub(super) id: &'a str,
    pub(super) title: &'a str,
    pub(super) closable: bool,
    pub(super) role: PanelRole,
    pub(super) default_region: Region,
    pub(super) default_floating: bool,
}

impl DockState {
    pub(super) fn is_known_panel(&self, panel: &str) -> bool {
        self.descriptor_for(panel).is_some()
    }

    pub(super) fn descriptor_for<'a>(&'a self, id: &str) -> Option<PanelDescriptorView<'a>> {
        panels::descriptor(id)
            .filter(|descriptor| self.available_builtin_panels.contains(descriptor.id))
            .map(|descriptor| PanelDescriptorView {
                id: descriptor.id,
                title: descriptor.title,
                closable: descriptor.closable,
                role: descriptor.role,
                default_region: descriptor.region.into(),
                default_floating: false,
            })
            .or_else(|| {
                self.managed_panels
                    .iter()
                    .find(|descriptor| descriptor.id == id)
                    .map(|descriptor| PanelDescriptorView {
                        id: descriptor.id.as_str(),
                        title: descriptor.title.as_str(),
                        closable: descriptor.closable,
                        role: descriptor.role,
                        default_region: descriptor.default_region,
                        default_floating: descriptor.default_floating,
                    })
            })
    }

    pub(super) fn window_menu_entries(&self) -> Vec<WindowMenuEntry> {
        self.descriptors_for_menu()
            .into_iter()
            .map(|descriptor| WindowMenuEntry {
                id: SharedString::from(descriptor.id),
                title: SharedString::from(descriptor.title),
                open: self.tree.is_mounted(descriptor.id)
                    || self.floating.iter().any(|panel| panel == descriptor.id),
                closable: descriptor.closable,
            })
            .collect()
    }

    fn descriptors_for_menu(&self) -> Vec<PanelDescriptorView<'_>> {
        let mut descriptors =
            registry::descriptors_for_availability(&self.available_builtin_panels)
                .iter()
                .map(|descriptor| PanelDescriptorView {
                    id: descriptor.id,
                    title: descriptor.title,
                    closable: descriptor.closable,
                    role: descriptor.role,
                    default_region: descriptor.region.into(),
                    default_floating: false,
                })
                .collect::<Vec<_>>();
        let mut managed = self
            .managed_panels
            .iter()
            .map(|descriptor| PanelDescriptorView {
                id: descriptor.id.as_str(),
                title: descriptor.title.as_str(),
                closable: descriptor.closable,
                role: descriptor.role,
                default_region: descriptor.default_region,
                default_floating: descriptor.default_floating,
            })
            .collect::<Vec<_>>();
        managed.sort_by(|a, b| a.title.cmp(b.title).then_with(|| a.id.cmp(b.id)));
        descriptors.extend(managed);
        descriptors
    }
}
