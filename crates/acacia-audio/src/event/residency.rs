use std::collections::BTreeSet;
use std::sync::Arc;

use super::{AudioEventDefinition, Instrument};
use crate::{AudioBankId, AudioBankLease, AudioBanks, AudioError};

/// Acquire before concurrency admission, so a missing or unloading bank cannot
/// steal a playing event. Failed admission drops every newly acquired lease.
pub(super) fn retain(
    banks: &AudioBanks,
    definition: &AudioEventDefinition,
    inherited: &[Arc<AudioBankLease>],
) -> Result<Vec<Arc<AudioBankLease>>, AudioError> {
    let mut ids = BTreeSet::new();
    for reference in references(definition) {
        let Some(reference) = reference.strip_prefix("bank:") else {
            continue;
        };
        let (id, _) = reference
            .split_once('/')
            .ok_or_else(|| crate::bank::invalid("invalid bank asset reference"))?;
        let id = id
            .parse::<u64>()
            .map_err(|_| crate::bank::invalid("invalid bank asset identity"))?;
        ids.insert(AudioBankId(id));
    }
    ids.into_iter()
        .map(|id| {
            // A child can use its parent's retained bank after unload is
            // requested. Unrelated starts still require a new, accepted lease.
            inherited
                .iter()
                .find(|lease| lease.bank() == id)
                .map_or_else(
                    || banks.retain(id).map(Arc::new),
                    |lease| Ok(Arc::clone(lease)),
                )
        })
        .collect()
}

fn references(definition: &AudioEventDefinition) -> Vec<&str> {
    let mut references: Vec<_> = match &definition.instrument {
        Instrument::Single { clip } => vec![clip.as_str()],
        Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => {
            clips.iter().map(String::as_str).collect()
        }
        Instrument::Layered { layers } => layers.iter().map(|layer| layer.clip.as_str()).collect(),
        Instrument::Nested { event, .. } => vec![event.as_str()],
        Instrument::Snapshot { snapshot, .. } => vec![snapshot.as_str()],
        Instrument::Command { command } => command.event().into_iter().collect(),
        Instrument::Programmer { .. } => Vec::new(),
    };
    references.extend(
        definition
            .timeline
            .actions
            .iter()
            .filter_map(|action| action.command.event()),
    );
    references.extend(
        definition
            .timeline
            .transitions
            .iter()
            .filter_map(|transition| {
                transition
                    .instrument
                    .as_ref()
                    .map(|instrument| instrument.clip.as_str())
            }),
    );
    #[cfg(feature = "convolution")]
    for effect in &definition.effects {
        if let crate::DspEffectConfig::ConvolutionReverb { ir, .. } = &effect.effect {
            references.push(ir);
        }
    }
    references
}
