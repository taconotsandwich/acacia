use acacia_ecs::World;

use crate::{Tween, TweenBindings, TweenClip, TweenError, TweenHandle, TweenOutcome, TweenSettings, runtime::Control};

/// A sequence built in steps and played by handle, over a [`TweenClip`].
pub struct TweenSequence {
    clip: TweenClip,
    playback: Option<TweenHandle>,
    started: bool,
    disposed: bool,
}

impl Default for TweenSequence {
    fn default() -> Self {
        Self::create()
    }
}

impl TweenSequence {
    pub fn create() -> Self {
        Self {
            clip: TweenClip::sequence(),
            playback: None,
            started: false,
            disposed: false,
        }
    }

    pub fn append(&mut self, child: TweenClip) -> Result<&mut Self, TweenError> {
        self.require_editable()?;
        self.clip = self.clip.append(child)?;
        Ok(self)
    }
    pub fn join(&mut self, child: TweenClip) -> Result<&mut Self, TweenError> {
        self.require_editable()?;
        self.clip = self.clip.join(child)?;
        Ok(self)
    }
    pub fn insert(&mut self, at_seconds: f64, child: TweenClip) -> Result<&mut Self, TweenError> {
        self.require_editable()?;
        self.clip = self.clip.insert(at_seconds, child)?;
        Ok(self)
    }
    pub fn append_interval(&mut self, seconds: f64) -> Result<&mut Self, TweenError> {
        self.append(TweenClip::delay(seconds)?)
    }
    pub(crate) fn append_callback(
        &mut self,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&mut Self, TweenError> {
        self.append(TweenClip::native_callback(callback))
    }
    pub(crate) fn insert_callback(
        &mut self,
        at_seconds: f64,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&mut Self, TweenError> {
        self.insert(at_seconds, TweenClip::native_callback(callback))
    }
    pub fn with(&mut self, settings: TweenSettings) -> Result<&mut Self, TweenError> {
        self.require_editable()?;
        self.clip = self.clip.with(settings)?;
        Ok(self)
    }
    pub fn to_clip(&self) -> Result<TweenClip, TweenError> {
        if self.disposed {
            return Err(TweenError::InvalidComposition);
        }
        Ok(self.clip.clone())
    }
    /// Starts this sequence. It cannot be edited once played, and plays again
    /// only after its last playback ends.
    pub fn play(&mut self, tween: &mut Tween, bindings: &TweenBindings) -> Result<TweenHandle, TweenError> {
        let active = self.playback.is_some_and(|handle| handle.is_active(tween));
        self.begin(active, |clip| clip.play(tween, bindings))
    }
    /// Kills the playback this sequence last started.
    pub fn kill(&self, tween: &mut Tween) -> Result<(), TweenError> {
        if let Some(handle) = &self.playback {
            handle.kill(tween)?;
        }
        Ok(())
    }
    pub(crate) fn play_in_world(
        &mut self,
        world: &mut World,
        bindings: &TweenBindings,
    ) -> Result<TweenHandle, TweenError> {
        let active = self
            .playback
            .is_some_and(|handle| crate::runtime::is_active(world, handle.id()));
        self.begin(active, |clip| crate::runtime::play(world, clip, bindings))
    }
    pub(crate) fn kill_in_world(&self, world: &mut World) -> Result<(), TweenError> {
        if let Some(handle) = &self.playback {
            crate::runtime::control(world, handle, Control::Terminate(TweenOutcome::Killed))?;
        }
        Ok(())
    }
    pub(crate) fn dispose(&mut self, world: &mut World) -> Result<(), TweenError> {
        if !self.disposed {
            self.kill_in_world(world)?;
            self.disposed = true;
        }
        Ok(())
    }
    fn begin(
        &mut self,
        active: bool,
        play: impl FnOnce(&TweenClip) -> Result<TweenHandle, TweenError>,
    ) -> Result<TweenHandle, TweenError> {
        if self.disposed || active {
            return Err(TweenError::InvalidComposition);
        }
        let handle = play(&self.clip)?;
        self.playback = Some(handle);
        self.started = true;
        Ok(handle)
    }
    fn require_editable(&self) -> Result<(), TweenError> {
        if self.disposed || self.started {
            Err(TweenError::InvalidComposition)
        } else {
            Ok(())
        }
    }
}
