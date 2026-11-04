use acacia_ecs::World;

use crate::{
    TweenBindings, TweenCancellationToken, TweenClip, TweenError, TweenHandle, TweenSettings,
    handle::TweenWait,
};

/// Compatibility builder. Every node and playback operation uses the clip runtime.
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
    pub fn append_callback(
        &mut self,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&mut Self, TweenError> {
        self.append(TweenClip::callback(callback))
    }
    pub fn insert_callback(
        &mut self,
        at_seconds: f64,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&mut Self, TweenError> {
        self.insert(at_seconds, TweenClip::callback(callback))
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
    pub fn play(&mut self, world: &mut World) -> Result<TweenHandle, TweenError> {
        self.play_with(world, &TweenBindings::new())
    }
    pub fn play_with(
        &mut self,
        world: &mut World,
        bindings: &TweenBindings,
    ) -> Result<TweenHandle, TweenError> {
        if self.disposed
            || self
                .playback
                .as_ref()
                .is_some_and(|handle| handle.is_active(world))
        {
            return Err(TweenError::InvalidComposition);
        }
        let handle = self.clip.play_with(world, bindings)?;
        self.playback = Some(handle.clone());
        self.started = true;
        Ok(handle)
    }
    pub fn play_async(
        &mut self,
        world: &mut World,
        cancellation: Option<&TweenCancellationToken>,
    ) -> Result<TweenWait, TweenError> {
        self.play(world)?.wait_async(world, cancellation)
    }
    pub fn play_async_with(
        &mut self,
        world: &mut World,
        bindings: &TweenBindings,
        cancellation: Option<&TweenCancellationToken>,
    ) -> Result<TweenWait, TweenError> {
        self.play_with(world, bindings)?
            .wait_async(world, cancellation)
    }
    pub fn kill(&self, world: &mut World) -> Result<(), TweenError> {
        if let Some(handle) = &self.playback {
            handle.kill(world)?;
        }
        Ok(())
    }
    pub fn dispose(&mut self, world: &mut World) -> Result<(), TweenError> {
        if !self.disposed {
            self.kill(world)?;
            self.disposed = true;
        }
        Ok(())
    }
    fn require_editable(&self) -> Result<(), TweenError> {
        if self.disposed || self.started {
            Err(TweenError::InvalidComposition)
        } else {
            Ok(())
        }
    }
}
