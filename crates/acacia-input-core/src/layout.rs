//! Device layouts: the controls a kind of device has, each read from a
//! typed `.acaciadata` source shipped with its provider. A layout may extend
//! another and then has every control and usage of its base, so a device
//! whose layout extends `Gamepad` binds wherever a `Gamepad` path does.
//!
//! A control keeps the name of the layout that declares it: a pad whose
//! layout extends `Gamepad` reports `Gamepad/South`, and its own extra
//! controls under its own name (`DualSense/Touchpad`).

use crate::hash::HashMap;
use crate::provider::DeviceInfo;
use crate::types::ActionValueType;
use serde::Deserialize;

/// The value a layout control produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutValue {
    Button,
    Axis,
    Vector2,
    Vector3,
    Quaternion,
    Pose,
}

impl LayoutValue {
    /// The value type a control of this kind reports.
    pub fn value_type(self) -> ActionValueType {
        match self {
            Self::Button => ActionValueType::Button,
            Self::Axis => ActionValueType::Axis,
            Self::Vector2 => ActionValueType::Vector2,
            Self::Vector3 => ActionValueType::Vector3,
            Self::Quaternion => ActionValueType::Quaternion,
            Self::Pose => ActionValueType::Pose,
        }
    }
}

/// One control as a layout file declares it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutControl {
    pub name: String,
    pub value: LayoutValue,
    /// The roles this control fills unless the provider moves them.
    #[serde(default)]
    pub usages: Vec<String>,
}

/// A layout file as written: its name, the layout it extends, and the
/// controls it adds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutFile {
    pub name: String,
    #[serde(default)]
    pub extends: Option<String>,
    #[serde(default)]
    pub controls: Vec<LayoutControl>,
}

#[cfg(feature = "layout-files")]
impl LayoutFile {
    /// Reads a typed InputDeviceLayoutAsset from canonical .acaciadata source.
    pub fn parse(source: &str) -> Result<Self, LayoutError> {
        let mut table: toml::Table = toml::from_str(source)
            .map_err(|error: toml::de::Error| LayoutError::Parse(error.to_string()))?;
        if table
            .remove("type")
            .and_then(|value| value.as_str().map(str::to_owned))
            != Some("InputDeviceLayoutAsset".to_owned())
        {
            return Err(LayoutError::Parse(
                "expected type = \"InputDeviceLayoutAsset\"".into(),
            ));
        }
        toml::Value::Table(table)
            .try_into()
            .map_err(|error: toml::de::Error| LayoutError::Parse(error.to_string()))
    }
}

/// Why a set of layout files does not load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    Parse(String),
    DuplicateLayout(String),
    UnknownBase {
        layout: String,
        base: String,
    },
    /// The layouts that extend each other in a ring, in `extends` order.
    Cycle(Vec<String>),
    /// A control name appears twice in one layout or along its bases.
    DuplicateControl {
        layout: String,
        control: String,
    },
    /// Two controls of one layout both claim a usage.
    DuplicateUsage {
        layout: String,
        usage: String,
    },
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "invalid layout file: {error}"),
            Self::DuplicateLayout(name) => write!(f, "layout '{name}' is declared twice"),
            Self::UnknownBase { layout, base } => {
                write!(f, "layout '{layout}' extends unknown layout '{base}'")
            }
            Self::Cycle(names) => write!(f, "layouts extend each other: {}", names.join(" -> ")),
            Self::DuplicateControl { layout, control } => {
                write!(f, "layout '{layout}' declares control '{control}' twice")
            }
            Self::DuplicateUsage { layout, usage } => {
                write!(f, "layout '{layout}' gives usage '{usage}' to two controls")
            }
        }
    }
}

impl std::error::Error for LayoutError {}

/// A control as a resolved layout has it: the layout that declares it, and
/// its declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedControl<'a> {
    pub layout: &'a str,
    pub control: &'a LayoutControl,
}

impl ResolvedControl<'_> {
    /// The control's path, `Layout/control`, named by the declaring layout.
    pub fn path(&self) -> String {
        format!("{}/{}", self.layout, self.control.name)
    }
}

/// Every known layout, with inheritance resolved.
#[derive(Debug, Clone, Default)]
pub struct LayoutTable {
    files: Vec<LayoutFile>,
    index: HashMap<String, usize>,
    /// Per layout, the layouts it is: itself first, then each base in turn.
    chains: Vec<Vec<usize>>,
}

impl LayoutTable {
    /// Resolves `files` together, so a base may come after the layouts that
    /// extend it.
    pub fn new(files: Vec<LayoutFile>) -> Result<Self, LayoutError> {
        let mut index = HashMap::default();
        for (position, file) in files.iter().enumerate() {
            if index.insert(file.name.clone(), position).is_some() {
                return Err(LayoutError::DuplicateLayout(file.name.clone()));
            }
        }
        let chains = (0..files.len())
            .map(|start| chain(&files, &index, start))
            .collect::<Result<Vec<_>, _>>()?;
        let table = Self {
            files,
            index,
            chains,
        };
        for layout in table.layouts() {
            layout.check()?;
        }
        Ok(table)
    }

    /// This table with `files` added.
    pub fn with(&self, files: impl IntoIterator<Item = LayoutFile>) -> Result<Self, LayoutError> {
        let mut all = self.files.clone();
        all.extend(files);
        Self::new(all)
    }

    pub fn get(&self, name: &str) -> Option<Layout<'_>> {
        self.index
            .get(name)
            .map(|&index| Layout { table: self, index })
    }

    pub fn layouts(&self) -> impl Iterator<Item = Layout<'_>> {
        (0..self.files.len()).map(|index| Layout { table: self, index })
    }

    /// Whether `layout` is `base` or extends it. A layout the table does not
    /// know is only itself.
    pub fn is(&self, layout: &str, base: &str) -> bool {
        layout == base || self.get(layout).is_some_and(|layout| layout.is(base))
    }

    /// The control a `Layout/control` path names, when that layout declares
    /// it. Inherited controls are named by the layout that declares them.
    pub fn control(&self, path: &str) -> Option<ResolvedControl<'_>> {
        let (layout, control) = path.split_once('/')?;
        let file = &self.files[*self.index.get(layout)?];
        file.controls
            .iter()
            .find(|declared| declared.name == control)
            .map(|control| ResolvedControl {
                layout: &file.name,
                control,
            })
    }
}

fn chain(
    files: &[LayoutFile],
    index: &HashMap<String, usize>,
    start: usize,
) -> Result<Vec<usize>, LayoutError> {
    let mut chain = vec![start];
    let mut current = start;
    while let Some(base) = &files[current].extends {
        let Some(&next) = index.get(base) else {
            return Err(LayoutError::UnknownBase {
                layout: files[current].name.clone(),
                base: base.clone(),
            });
        };
        if let Some(seen) = chain.iter().position(|&layout| layout == next) {
            let mut ring: Vec<String> = chain[seen..]
                .iter()
                .map(|&layout| files[layout].name.clone())
                .collect();
            ring.push(files[next].name.clone());
            return Err(LayoutError::Cycle(ring));
        }
        chain.push(next);
        current = next;
    }
    Ok(chain)
}

/// One resolved layout.
#[derive(Clone, Copy)]
pub struct Layout<'a> {
    table: &'a LayoutTable,
    index: usize,
}

impl<'a> Layout<'a> {
    pub fn name(&self) -> &'a str {
        &self.table.files[self.index].name
    }

    /// The layout this one extends.
    pub fn base(&self) -> Option<Layout<'a>> {
        self.table.chains[self.index].get(1).map(|&index| Layout {
            table: self.table,
            index,
        })
    }

    /// This layout, then each of its bases.
    pub fn chain(&self) -> impl Iterator<Item = Layout<'a>> + 'a + use<'a> {
        let table = self.table;
        table.chains[self.index]
            .iter()
            .map(move |&index| Layout { table, index })
    }

    /// Whether this layout is `base` or extends it.
    pub fn is(&self, base: &str) -> bool {
        self.chain().any(|layout| layout.name() == base)
    }

    /// Every control, the root layout's first and this layout's own last.
    pub fn controls(&self) -> Vec<ResolvedControl<'a>> {
        let mut layouts: Vec<_> = self.chain().collect();
        layouts.reverse();
        layouts
            .into_iter()
            .flat_map(|layout| {
                let file = &layout.table.files[layout.index];
                file.controls.iter().map(|control| ResolvedControl {
                    layout: &file.name,
                    control,
                })
            })
            .collect()
    }

    /// The control named `name`, declared here or by a base.
    pub fn control(&self, name: &str) -> Option<ResolvedControl<'a>> {
        self.controls()
            .into_iter()
            .find(|resolved| resolved.control.name == name)
    }

    /// The control that fills `usage`: the nearest layout that gives the
    /// usage to one of its controls wins, so a layout can move a usage its
    /// base assigned.
    pub fn usage(&self, usage: &str) -> Option<ResolvedControl<'a>> {
        self.chain().find_map(|layout| {
            let file = &layout.table.files[layout.index];
            file.controls
                .iter()
                .find(|control| control.usages.iter().any(|name| name == usage))
                .map(|control| ResolvedControl {
                    layout: &file.name,
                    control,
                })
        })
    }

    /// Every usage this layout fills, each once, with its control.
    pub fn usages(&self) -> Vec<(&'a str, ResolvedControl<'a>)> {
        let mut names: Vec<&'a str> = Vec::new();
        for layout in self.chain() {
            for control in &layout.table.files[layout.index].controls {
                for usage in &control.usages {
                    if !names.contains(&usage.as_str()) {
                        names.push(usage);
                    }
                }
            }
        }
        names
            .into_iter()
            .filter_map(|name| self.usage(name).map(|control| (name, control)))
            .collect()
    }

    /// Where `device` differs from this layout. A provider declares a
    /// device by its layout, so the device lists exactly the layout's
    /// controls, each with the layout's value kind.
    pub fn declaration_errors(&self, device: &DeviceInfo) -> Vec<String> {
        let id = device.id.0;
        let mut errors = Vec::new();
        if device.layout != self.name() {
            errors.push(format!(
                "device {id} names layout '{}', not '{}'",
                device.layout,
                self.name()
            ));
        }
        let controls = self.controls();
        for resolved in &controls {
            let control = resolved.control;
            match device
                .controls
                .iter()
                .find(|declared| declared.name == control.name)
            {
                None => errors.push(format!("device {id} lacks {}", resolved.path())),
                Some(declared) if declared.value_type != control.value.value_type() => {
                    errors.push(format!(
                        "device {id} declares {} as {:?}, its layout as {:?}",
                        resolved.path(),
                        declared.value_type,
                        control.value
                    ));
                }
                Some(_) => {}
            }
        }
        for declared in &device.controls {
            if !controls
                .iter()
                .any(|resolved| resolved.control.name == declared.name)
            {
                errors.push(format!(
                    "device {id} declares {}, which layout '{}' lacks",
                    declared.name,
                    self.name()
                ));
            }
        }
        errors
    }

    fn check(&self) -> Result<(), LayoutError> {
        let controls = self.controls();
        for (position, resolved) in controls.iter().enumerate() {
            if controls[..position]
                .iter()
                .any(|earlier| earlier.control.name == resolved.control.name)
            {
                return Err(LayoutError::DuplicateControl {
                    layout: self.name().to_owned(),
                    control: resolved.control.name.clone(),
                });
            }
        }
        let own = &self.table.files[self.index].controls;
        for (position, control) in own.iter().enumerate() {
            for usage in &control.usages {
                if own[..position]
                    .iter()
                    .any(|earlier| earlier.usages.contains(usage))
                {
                    return Err(LayoutError::DuplicateUsage {
                        layout: self.name().to_owned(),
                        usage: usage.clone(),
                    });
                }
            }
        }
        Ok(())
    }
}
