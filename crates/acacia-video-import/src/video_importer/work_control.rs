use super::*;

pub(super) struct WorkControl<'a> {
    source: &'a Path,
    seconds: f64,
    deadline: Option<Instant>,
    stage: Cell<&'static str>,
}

impl<'a> WorkControl<'a> {
    pub(super) fn new(source: &'a Path, seconds: f64, deadline: Option<Instant>) -> Self {
        Self {
            source,
            seconds,
            deadline,
            stage: Cell::new("probing"),
        }
    }

    pub(super) fn check(
        &self,
        progress: &dyn ImportProgressSink,
    ) -> Result<(), AssetRegistryError> {
        if progress.is_cancelled() {
            return Err(AssetRegistryError::Import(
                "video import was cancelled".into(),
            ));
        }
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(video_work_error(
                acacia_video::VideoError::Interrupted,
                self.stage.get(),
                self.source,
                self.seconds,
                self.deadline,
            ));
        }
        Ok(())
    }

    pub(super) fn stage(
        &self,
        progress: &mut dyn ImportProgressSink,
        stage: &'static str,
        total: Option<u64>,
    ) -> Result<(), AssetRegistryError> {
        self.stage.set(stage);
        self.check(progress)?;
        progress.report(progress_update(stage, 0, total));
        #[cfg(feature = "import-worker-fixtures")]
        self.block_fixture_stage(stage);
        self.check(progress)
    }

    #[cfg(feature = "import-worker-fixtures")]
    fn block_fixture_stage(&self, stage: &str) {
        let marker = self.source.with_extension("block-stage");
        if fs::read_to_string(&marker).ok().as_deref() == Some(stage) {
            let entered = self.source.with_extension("entered");
            let pending = self.source.with_extension("entered-pending");
            fs::write(&pending, std::process::id().to_string()).expect("write stage fixture pid");
            fs::rename(pending, entered).expect("publish complete stage fixture pid");
            loop {
                std::thread::park();
            }
        }
    }
}
