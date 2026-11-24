use super::*;

/// A sibling artifact that becomes visible only after every byte is written.
pub(super) struct PendingVideoOutput {
    temporary_path: Option<PathBuf>,
    transcoded_media_path: PathBuf,
    output_path: PathBuf,
}

impl PendingVideoOutput {
    pub(super) fn new(
        output_path: PathBuf,
        asset_id: acacia_core::AssetId,
    ) -> std::io::Result<Self> {
        let temporary_path = temporary_output_path(&output_path, asset_id);
        let transcoded_media_path = temporary_transcoded_media_path(&output_path, asset_id);
        remove_stale_file(&temporary_path)?;
        remove_stale_file(&transcoded_media_path)?;
        Ok(Self {
            temporary_path: Some(temporary_path),
            transcoded_media_path,
            output_path,
        })
    }

    pub(super) fn path(&self) -> &Path {
        self.temporary_path
            .as_deref()
            .expect("a pending video output keeps its path until publication")
    }

    pub(super) fn transcoded_media_path(&self) -> &Path {
        &self.transcoded_media_path
    }

    pub(super) fn output_path(&self) -> &Path {
        &self.output_path
    }

    pub(super) fn wrap_transcoded(
        &self,
        progress: &dyn ImportProgressSink,
        control: &WorkControl,
    ) -> Result<(), AssetRegistryError> {
        let payload_len = fs::metadata(&self.transcoded_media_path)?.len();
        let header = acacia_video::canonical_video_artifact_header_v1(payload_len);
        let mut media = fs::File::open(&self.transcoded_media_path)?;
        let mut artifact = fs::File::create(self.path())?;
        artifact.write_all(&header)?;
        copy_stream_with_cancellation(&mut media, &mut artifact, progress, control)?;
        artifact.flush()?;
        fs::remove_file(&self.transcoded_media_path)?;
        Ok(())
    }

    pub(super) fn publish(mut self) -> std::io::Result<PathBuf> {
        let temporary_path = self
            .temporary_path
            .take()
            .expect("a pending video output is published once");
        if let Err(error) = fs::rename(&temporary_path, &self.output_path) {
            self.temporary_path = Some(temporary_path);
            return Err(error);
        }
        Ok(self.output_path.clone())
    }
}

impl Drop for PendingVideoOutput {
    fn drop(&mut self) {
        if let Some(path) = self.temporary_path.as_ref() {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_file(&self.transcoded_media_path);
    }
}
