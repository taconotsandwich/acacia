//! Routing commands as field edits: where a bus feeds, its sends and their
//! taps, its sidechain, and its VCA. Each is checked whole against the rules
//! of the mixer before the first edit reaches the file.

use acacia_audio::{AudioConfig, SendTap};
use acacia_audio_mixer::event::automation::MASTER_BUS;
use acacia_audio_mixer::{
    config::BusConfig, config::RetiredBusConfig, config::SendConfig, config::SidechainConfig,
    config::VcaConfig,
};
use acacia_bindgen::audio_bus_gen::AudioBusEntry;
use serde::Deserialize;

use super::plans::{bus_index, checked, declared_mixer, named_by, parent_of, removal_of};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

/// A send as the routing page edits it.
#[derive(Clone, Debug, PartialEq)]
pub struct SendChoice {
    pub source: String,
    pub target: String,
    pub level: f32,
    pub tap: SendTap,
}

impl SendChoice {
    fn config(&self) -> SendConfig {
        SendConfig {
            source: self.source.clone(),
            target: self.target.clone(),
            level: self.level,
            tap: self.tap,
        }
    }
}

/// A send's tap from its text. Blank is the runtime's default.
pub fn parse_tap(text: &str) -> Result<SendTap, String> {
    match text.trim() {
        "" | "PostFader" => Ok(SendTap::PostFader),
        "PreFader" => Ok(SendTap::PreFader),
        other => Err(format!(
            "'{other}' is not a send tap. Use PreFader or PostFader."
        )),
    }
}

/// Feed `bus` into `parent`. Blank means Master, written out because a bus
/// named with a slash would otherwise infer its parent from the name.
pub fn plan_set_parent(text: &str, bus: &str, parent: &str) -> Result<Vec<FieldEdit>, String> {
    let mut config = declared_mixer(text)?;
    let index = bus_index(&config, bus)?;
    let parent = match parent.trim() {
        "" => MASTER_BUS,
        parent => parent,
    };
    config.buses[index].parent = Some(parent.to_string());
    checked(&config)?;
    Ok(vec![FieldEdit::set(
        format!("buses[{index}].parent"),
        parent,
    )])
}

pub fn plan_add_send(text: &str, send: &SendChoice) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let index = config.sends.len();
    config.sends.push(send.config());
    checked(&config)?;
    Ok(vec![
        FieldEdit::Add {
            path: "sends".into(),
        },
        FieldEdit::set(format!("sends[{index}].source"), &*send.source),
        FieldEdit::set(format!("sends[{index}].target"), &*send.target),
        FieldEdit::set(format!("sends[{index}].level"), send.level.to_string()),
        FieldEdit::set(format!("sends[{index}].tap"), tap_text(send.tap)),
    ])
}

/// Change the send at `index`, editing only the fields that differ.
pub fn plan_set_send(
    text: &str,
    index: usize,
    send: &SendChoice,
) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let current = send_at(&config, index)?.clone();
    config.sends[index] = send.config();
    checked(&config)?;
    let path = |key: &str| format!("sends[{index}].{key}");
    let mut edits = Vec::new();
    if current.source != send.source {
        edits.push(FieldEdit::set(path("source"), &*send.source));
    }
    if current.target != send.target {
        edits.push(FieldEdit::set(path("target"), &*send.target));
    }
    if current.level != send.level {
        edits.push(FieldEdit::set(path("level"), send.level.to_string()));
    }
    if current.tap != send.tap {
        edits.push(FieldEdit::set(path("tap"), tap_text(send.tap)));
    }
    Ok(edits)
}

pub fn plan_remove_send(text: &str, index: usize) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    send_at(&config, index)?;
    config.sends.remove(index);
    checked(&config)?;
    Ok(vec![FieldEdit::Remove {
        path: "sends".into(),
        index,
    }])
}

fn send_at(config: &AudioConfig, index: usize) -> Result<&SendConfig, String> {
    config
        .sends
        .get(index)
        .ok_or_else(|| format!("The mixer has no send {index}."))
}

fn tap_text(tap: SendTap) -> &'static str {
    match tap {
        SendTap::PreFader => "PreFader",
        SendTap::PostFader => "PostFader",
    }
}

/// Duck `bus` by `sidechain`, adding the table when the bus has none.
pub fn plan_set_sidechain(
    text: &str,
    bus: &str,
    sidechain: &SidechainConfig,
) -> Result<Vec<FieldEdit>, String> {
    let mut config = declared_mixer(text)?;
    let index = bus_index(&config, bus)?;
    let path = format!("buses[{index}].sidechain");
    let mut edits = Vec::new();
    if config.buses[index].sidechain.is_none() {
        edits.push(FieldEdit::set(path.clone(), "{}"));
    }
    config.buses[index].sidechain = Some(sidechain.clone());
    checked(&config)?;
    edits.push(FieldEdit::set(
        format!("{path}.key_bus"),
        &*sidechain.key_bus,
    ));
    for (key, value) in [
        ("threshold_db", sidechain.threshold_db),
        ("ratio", sidechain.ratio),
        ("attack_ms", sidechain.attack_ms),
        ("release_ms", sidechain.release_ms),
    ] {
        edits.push(FieldEdit::set(format!("{path}.{key}"), value.to_string()));
    }
    Ok(edits)
}

pub fn plan_clear_sidechain(text: &str, bus: &str) -> Result<Vec<FieldEdit>, String> {
    let config = declared_mixer(text)?;
    let index = bus_index(&config, bus)?;
    if config.buses[index].sidechain.is_none() {
        return Err(format!("Bus '{bus}' has no sidechain."));
    }
    Ok(vec![FieldEdit::set(
        format!("buses[{index}].sidechain"),
        "",
    )])
}

pub fn plan_add_vca(text: &str, name: &str, volume_db: f32) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let index = config.vcas.len();
    config.vcas.push(VcaConfig {
        name: name.to_string(),
        volume_db,
    });
    checked(&config)?;
    Ok(vec![
        FieldEdit::Add {
            path: "vcas".into(),
        },
        FieldEdit::set(format!("vcas[{index}].name"), name),
        FieldEdit::set(format!("vcas[{index}].volume_db"), volume_db.to_string()),
    ])
}

/// Remove the VCA `name`, which no bus may still belong to.
pub fn plan_remove_vca(text: &str, name: &str) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let index = config
        .vcas
        .iter()
        .position(|vca| vca.name == name)
        .ok_or_else(|| format!("The mixer declares no VCA '{name}'."))?;
    if let Some(member) = config
        .buses
        .iter()
        .find(|bus| bus.vca.as_deref() == Some(name))
    {
        return Err(format!(
            "VCA '{name}' still controls bus '{}'.",
            member.name
        ));
    }
    config.vcas.remove(index);
    checked(&config)?;
    Ok(vec![FieldEdit::Remove {
        path: "vcas".into(),
        index,
    }])
}

/// Put `bus` under the VCA `vca`, or under none when it is blank.
pub fn plan_set_vca_member(text: &str, bus: &str, vca: &str) -> Result<Vec<FieldEdit>, String> {
    let mut config = declared_mixer(text)?;
    let index = bus_index(&config, bus)?;
    let vca = vca.trim();
    config.buses[index].vca = (!vca.is_empty()).then(|| vca.to_string());
    checked(&config)?;
    Ok(vec![FieldEdit::set(format!("buses[{index}].vca"), vca)])
}

/// A document outside the mixer that names a bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusUse {
    pub path: String,
    pub what: &'static str,
}

/// What removing `bus` does, line by line, or what keeps it from going. `uses`
/// lists the documents that name it, which the mixer's own rules cannot see.
pub fn removal_consequences(
    text: &str,
    resolved: &[AudioBusEntry],
    bus: &str,
    uses: &[BusUse],
) -> Result<Vec<String>, String> {
    let config = declared_mixer(text)?;
    let declared = &config.buses[bus_index(&config, bus)?];
    let mut lines: Vec<String> = named_by(&config, bus)
        .into_iter()
        .map(|by| format!("Blocked: it is still named by {by}."))
        .collect();
    let (id, replacement) = removal_of(declared, resolved)?;
    lines.push(format!(
        "Its id {id} is retired, and sound routed to the id goes to '{replacement}'."
    ));
    if let Some(vca) = &declared.vca {
        lines.push(format!("It leaves VCA '{vca}'."));
    }
    if !declared.effects.is_empty() {
        lines.push(format!(
            "Its {} effects are removed with it.",
            declared.effects.len()
        ));
    }
    if let Some(sidechain) = &declared.sidechain {
        lines.push(format!(
            "Its sidechain from '{}' is removed with it.",
            sidechain.key_bus
        ));
    }
    lines.extend(uses.iter().map(|used| {
        format!(
            "{} {} and will no longer find it by name.",
            used.path, used.what
        )
    }));
    Ok(lines)
}

/// The routing a file declares, read without the mixer's rules so that a file
/// that breaks them can still be shown.
#[derive(Clone, Debug, Deserialize, Default)]
pub struct Routing {
    #[serde(default = "default_buses")]
    pub buses: Vec<BusConfig>,
    #[serde(default)]
    pub sends: Vec<SendConfig>,
    #[serde(default)]
    pub vcas: Vec<VcaConfig>,
    #[serde(default)]
    pub retired_buses: Vec<RetiredBusConfig>,
}

fn default_buses() -> Vec<BusConfig> {
    AudioConfig::default().buses
}

impl Routing {
    pub fn of(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| error.to_string())
    }

    fn knows(&self, bus: &str) -> bool {
        bus == MASTER_BUS || self.buses.iter().any(|declared| declared.name == bus)
    }

    /// The buses, each under what it feeds, one a line.
    pub fn tree(&self) -> String {
        let mut lines = vec![MASTER_BUS.to_string()];
        let mut placed = vec![false; self.buses.len()];
        self.children_of(MASTER_BUS, 1, &mut placed, &mut lines);
        for (index, bus) in self.buses.iter().enumerate() {
            if !placed[index] {
                lines.push(format!(
                    "{} (does not reach Master, feeds {})",
                    bus.name,
                    parent_of(bus)
                ));
            }
        }
        lines.join("\n")
    }

    fn children_of(
        &self,
        parent: &str,
        depth: usize,
        placed: &mut [bool],
        lines: &mut Vec<String>,
    ) {
        for (index, bus) in self.buses.iter().enumerate() {
            if placed[index] || parent_of(bus) != parent {
                continue;
            }
            placed[index] = true;
            let vca = bus
                .vca
                .as_deref()
                .map(|vca| format!(" [VCA {vca}]"))
                .unwrap_or_default();
            lines.push(format!("{}{}{vca}", "  ".repeat(depth), bus.name));
            self.children_of(&bus.name, depth + 1, placed, lines);
        }
    }

    pub fn sends_text(&self) -> String {
        lines_or(self.sends.iter().enumerate().map(|(index, send)| {
            format!(
                "{index}: {} -> {} at {} {}",
                send.source,
                send.target,
                send.level,
                tap_text(send.tap)
            )
        }))
    }

    pub fn vcas_text(&self) -> String {
        lines_or(self.vcas.iter().map(|vca| {
            let members = self
                .buses
                .iter()
                .filter(|bus| bus.vca.as_deref() == Some(vca.name.as_str()))
                .map(|bus| bus.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} {} dB: {members}", vca.name, vca.volume_db)
        }))
    }

    pub fn sidechains_text(&self) -> String {
        lines_or(self.buses.iter().filter_map(|bus| {
            let sidechain = bus.sidechain.as_ref()?;
            Some(format!(
                "{} ducked by {}: {} dB {}:1, {} ms in, {} ms out",
                bus.name,
                sidechain.key_bus,
                sidechain.threshold_db,
                sidechain.ratio,
                sidechain.attack_ms,
                sidechain.release_ms
            ))
        }))
    }

    pub fn retired_text(&self) -> String {
        lines_or(self.retired_buses.iter().map(|retired| {
            format!(
                "id {} {} -> {}",
                retired.id,
                retired.name.as_deref().unwrap_or("(unnamed)"),
                retired.replacement.as_deref().unwrap_or("(nothing)")
            )
        }))
    }
}

fn lines_or(lines: impl Iterator<Item = String>) -> String {
    let lines = lines.collect::<Vec<_>>();
    if lines.is_empty() {
        "None".to_string()
    } else {
        lines.join("\n")
    }
}

/// Every invalid reference in `text`, each named, and otherwise whatever else
/// the mixer's rules refuse, such as a cycle.
pub fn routing_problems(text: &str) -> Vec<String> {
    let routing = match Routing::of(text) {
        Ok(routing) => routing,
        Err(message) => return vec![message],
    };
    let mut problems = Vec::new();
    for bus in &routing.buses {
        let parent = parent_of(bus);
        if !routing.knows(parent) {
            problems.push(format!(
                "Bus '{}' feeds '{parent}', which the mixer does not declare.",
                bus.name
            ));
        }
        if let Some(vca) = &bus.vca
            && !routing.vcas.iter().any(|declared| &declared.name == vca)
        {
            problems.push(format!(
                "Bus '{}' belongs to VCA '{vca}', which the mixer does not declare.",
                bus.name
            ));
        }
        if let Some(sidechain) = &bus.sidechain
            && !routing.knows(&sidechain.key_bus)
        {
            problems.push(format!(
                "Bus '{}' is keyed by '{}', which the mixer does not declare.",
                bus.name, sidechain.key_bus
            ));
        }
    }
    for (index, send) in routing.sends.iter().enumerate() {
        for bus in [&send.source, &send.target] {
            if !routing.knows(bus) {
                problems.push(format!(
                    "Send {index} names '{bus}', which the mixer does not declare."
                ));
            }
        }
    }
    for retired in &routing.retired_buses {
        if let Some(replacement) = &retired.replacement
            && !routing.knows(replacement)
        {
            problems.push(format!(
                "Retired id {} is replaced by '{replacement}', which the mixer does not declare.",
                retired.id
            ));
        }
    }
    if problems.is_empty()
        && let Err(message) = load_mixer(text)
    {
        problems.push(message);
    }
    problems
}
