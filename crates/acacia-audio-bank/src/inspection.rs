use super::{AudioBankAssetKind, AudioBankId, Registry};
use acacia_audio_clock::ports::ControlHost;
use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBankAssetInspection {
    pub bank: AudioBankId,
    pub id: AssetId,
    pub name: String,
    pub kind: AudioBankAssetKind,
    pub reference: String,
}

impl<H: ControlHost> Registry<H> {
    pub(super) fn assets_where(
        &self,
        keep: impl Fn(AudioBankAssetKind) -> bool,
    ) -> Vec<AudioBankAssetInspection> {
        let mut assets = Vec::new();
        for (&id, bank) in self.banks.iter() {
            for (name, entry) in bank.entries.iter() {
                let kind = self.assets[entry.id.uuid().as_bytes()].value.kind();
                if keep(kind) {
                    assets.push(AudioBankAssetInspection {
                        bank: id,
                        id: entry.id,
                        name: name.clone(),
                        kind,
                        reference: format!("bank:{}/{}", id.0, name),
                    });
                }
            }
        }
        assets
    }
}
