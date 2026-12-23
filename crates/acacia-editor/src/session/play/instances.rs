//! The games of Play as one list: how an action reaches each of them, which
//! one has the focus, and whether Play goes on once one of them ended.

use crate::play::{PlayError, PlayFailedLoad, PlayLaunchValue, PlaySessionState, PlayViewport};

use super::error::{PlayInstanceError, SessionPlayError};
use super::instance::{PlayInstance, state_after_failure};
use super::{GameStart, GameViewSetup, PlayDomain, PlayInstanceStatus};

impl Default for PlayDomain {
    fn default() -> Self {
        Self {
            session_state: PlaySessionState::default(),
            instances: vec![PlayInstance::default()],
            focused: 0,
            game_view: GameViewSetup::default(),
            logs: Vec::new(),
            console_error_pause_enabled: false,
            console_collapse_enabled: false,
            console_clear_on_play: false,
        }
    }
}

impl PlayDomain {
    /// The instance that is there outside Play too.
    pub(super) fn first(&self) -> &PlayInstance {
        &self.instances[0]
    }

    /// The game the Game View and the panels show, and that input and edits
    /// go to. Outside Play it is the first instance.
    pub(super) fn focused(&self) -> &PlayInstance {
        &self.instances[self.focused]
    }

    pub(super) fn focused_mut(&mut self) -> &mut PlayInstance {
        &mut self.instances[self.focused]
    }

    pub(super) fn focused_index(&self) -> usize {
        self.focused
    }

    /// The games of Play in the order they started, those that ended
    /// included, until Play ends.
    pub(super) fn instance_statuses(&self) -> Vec<PlayInstanceStatus> {
        if !self.session_state.is_active() {
            return Vec::new();
        }
        self.instances.iter().map(PlayInstance::status).collect()
    }

    /// The newest value of each key the game `index` published.
    pub(super) fn published_values(&self, index: usize) -> &[PlayLaunchValue] {
        self.instances.get(index).map_or(&[], PlayInstance::published_values)
    }

    /// Do `action` to every game `which` picks, also after one fails, and
    /// return the failures.
    pub(super) fn each(
        &mut self,
        which: impl Fn(&PlayInstance) -> bool,
        mut action: impl FnMut(usize, &mut PlayInstance, &GameViewSetup) -> Result<(), SessionPlayError>,
    ) -> Vec<PlayInstanceError> {
        let mut failures = Vec::new();
        for (index, game) in self.instances.iter_mut().enumerate() {
            if !which(game) {
                continue;
            }
            if let Err(source) = action(index, game, &self.game_view) {
                failures.push(PlayInstanceError {
                    name: game.name().to_owned(),
                    source,
                });
            }
            self.game_view.follow_refusal(game);
            self.logs.extend(game.take_logs());
        }
        failures
    }

    /// What Play answers after `failures`. The only game's failure needs no
    /// name to tell it from another's.
    pub(super) fn outcome(&self, mut failures: Vec<PlayInstanceError>) -> Result<(), SessionPlayError> {
        if self.instances.len() > 1 && !failures.is_empty() {
            return Err(SessionPlayError::InstancesFailed(failures));
        }
        failures.pop().map_or(Ok(()), |failure| Err(failure.source))
    }

    /// Hold an instance for each of `count` games, each with a backend of
    /// its own.
    pub(super) fn add_instances(&mut self, count: usize) -> Result<(), PlayError> {
        let backend = self
            .first()
            .backend
            .as_ref()
            .expect("backend checked before world serialization");
        let extras = (1..count)
            .map(|_| {
                backend.new_instance().map(PlayInstance::with_backend).ok_or_else(|| {
                    PlayError::backend(format!("this play backend runs one game only, and Play starts {count}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.instances.extend(extras);
        Ok(())
    }

    /// Start each of `games` in its instance, up to the first refusal.
    pub(super) fn enter_in_order(
        &mut self,
        games: &[GameStart],
        project_root: &std::path::Path,
    ) -> Result<(), PlayError> {
        for (instance, game) in self.instances.iter_mut().zip(games) {
            let entered = instance.enter(game, project_root, &self.game_view);
            self.game_view.follow_refusal(instance);
            self.logs.extend(instance.take_logs());
            entered?;
        }
        Ok(())
    }

    /// Stop the games that started before one was refused, and leave those
    /// after it unstarted. The refusal is what the caller hears; a game that
    /// does not stop leaves Play stopping, and says why when it is stopped
    /// again.
    pub(super) fn abandon_enter(&mut self) {
        let _ = self.each(PlayInstance::is_running, |_, game, _| game.exit());
        for game in &mut self.instances {
            game.fail_unless_entered();
        }
        self.fail();
        self.drop_extras();
    }

    /// The state a failure leaves Play in: a game whose backend still runs
    /// waits for Play to stop it.
    pub(super) fn fail(&mut self) {
        self.session_state = state_after_failure(self.is_runtime_active());
    }

    /// The first game that shows frames, else the first one that runs.
    pub(super) fn first_to_show(&self) -> usize {
        let find = |wanted: fn(&PlayInstance) -> bool| self.instances.iter().position(wanted);
        find(|game| game.is_running() && game.presents_frames())
            .or_else(|| find(PlayInstance::is_running))
            .unwrap_or_default()
    }

    /// Follow the games that ended on their own. Play ends with an essential
    /// one, and with the last one, and the games still running then stop.
    /// Otherwise they run on, and one of them takes the focus of a game that
    /// ended.
    pub(super) fn follow_ended_games(&mut self) -> Vec<PlayInstanceError> {
        let essential_ended = self
            .instances
            .iter()
            .any(|game| game.is_essential() && !game.is_running());
        if essential_ended || !self.instances.iter().any(PlayInstance::is_running) {
            let failures = self.each(PlayInstance::is_running, |_, game, _| game.exit());
            self.fail();
            return failures;
        }
        if self.focused().is_running() {
            return Vec::new();
        }
        self.move_focus(self.first_to_show());
        self.send_viewport()
    }

    /// Give the running game `index` the focus. The game before it lets go
    /// of every key and button, as nothing more reaches it that would.
    pub(super) fn focus(&mut self, index: usize) -> Result<(), SessionPlayError> {
        if !self.instances.get(index).is_some_and(PlayInstance::is_running) {
            return Err(SessionPlayError::NoRunningInstance(index));
        }
        if index == self.focused {
            return Ok(());
        }
        let mut failures = self.each(PlayInstance::is_running, |_, game, _| game.release_held_input());
        self.move_focus(index);
        failures.extend(self.send_viewport());
        self.outcome(failures)
    }

    /// Show the game `index` in the panels that showed the focused one.
    pub(super) fn move_focus(&mut self, index: usize) {
        let Ok([before, next]) = self.instances.get_disjoint_mut([self.focused, index]) else {
            return;
        };
        before.hand_panels_to(next);
        self.focused = index;
    }

    /// Tell the focused game, and each other one that shows frames, the Game
    /// View's size, and which of them has its focus.
    pub(super) fn send_viewport(&mut self) -> Vec<PlayInstanceError> {
        let focused = self.focused;
        self.each(
            |_| true,
            |index, game, game_view| {
                let has_focus = index == focused;
                if !has_focus && !game.follows_game_view() {
                    return Ok(());
                }
                let viewport = PlayViewport {
                    focused: game_view.viewport.focused && has_focus,
                    ..game_view.viewport
                };
                game.set_viewport(viewport, game_view.frame_exporter.as_deref())
            },
        )
    }

    /// Let go of every instance but the first once Play has ended. What they
    /// failed to load is still for the host to hear of.
    pub(super) fn drop_extras(&mut self) {
        if self.session_state.is_active() {
            return;
        }
        self.move_focus(0);
        for mut extra in self.instances.split_off(1) {
            self.instances[0].keep_failed_loads(extra.take_failed_loads());
        }
        self.instances[0].leave_play();
    }

    pub(super) fn take_failed_loads(&mut self) -> Vec<PlayFailedLoad> {
        self.instances
            .iter_mut()
            .flat_map(PlayInstance::take_failed_loads)
            .collect()
    }
}

impl GameViewSetup {
    /// Share no more textures once `game` could not use them.
    fn follow_refusal(&mut self, game: &PlayInstance) {
        if game.refused_textures() {
            self.frame_exporter = None;
        }
    }
}
