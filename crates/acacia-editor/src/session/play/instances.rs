//! The games of Play as one list: how an action reaches each of them, which
//! one has the focus, and whether Play goes on once one of them ended.

use std::path::Path;

use crate::play::{PlayError, PlayFailedLoad, PlayLaunchValue, PlaySessionState, PlayViewport};

use super::error::{PlayInstanceError, SessionPlayError};
use super::instance::{PlayInstance, state_after_failure};
use super::plan_choice::PlanChoice;
use super::waiting::PlayingTime;
use super::{GameViewSetup, PlayDomain, PlayInstanceStatus};

impl Default for PlayDomain {
    fn default() -> Self {
        Self {
            session_state: PlaySessionState::default(),
            playing_time: PlayingTime::default(),
            instances: vec![PlayInstance::default()],
            focused: 0,
            game_view: GameViewSetup::default(),
            plan_choice: PlanChoice::default(),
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

    /// The games of Play in the order of their plan, those that wait and
    /// those that ended included, until Play ends.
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

    /// End Play after a failure: stop the games that run, and leave those
    /// that wait unstarted. The games that did not stop leave Play stopping,
    /// and are returned.
    pub(super) fn end_failed(&mut self) -> Vec<PlayInstanceError> {
        let failures = self.each(PlayInstance::is_running, |_, game, _| game.exit());
        self.stop_waiting(PlaySessionState::Failed);
        self.fail();
        failures
    }

    /// Leave the games that wait unstarted, in `state`.
    pub(super) fn stop_waiting(&mut self, state: PlaySessionState) {
        for game in &mut self.instances {
            game.stop_waiting(state);
        }
    }

    /// The state a failure leaves Play in: a game whose backend still runs
    /// waits for Play to stop it.
    pub(super) fn fail(&mut self) {
        self.set_state(state_after_failure(self.is_runtime_active()));
    }

    /// The first game that shows frames, else the first one that runs.
    pub(super) fn first_to_show(&self) -> usize {
        let find = |wanted: fn(&PlayInstance) -> bool| self.instances.iter().position(wanted);
        find(|game| game.is_running() && game.presents_frames())
            .or_else(|| find(PlayInstance::is_running))
            .unwrap_or_default()
    }

    /// Follow what the games did in a step, and start those that wait for
    /// nothing more. Play ends with an essential game, with the last one that
    /// runs, and with a game that cannot start; the games still running then
    /// stop.
    pub(super) fn follow_games(&mut self, project_root: &Path) -> Vec<PlayInstanceError> {
        self.look_for_awaited_values();
        let essential_ended = self
            .instances
            .iter()
            .any(|game| game.is_essential() && game.has_ended());
        let started = if essential_ended {
            Ok(false)
        } else {
            self.start_ready_games(project_root)
        };
        let (started, mut failures) = match started {
            Ok(started) => (started, self.lost_waits()),
            Err(refused) => (false, vec![refused.into_failure()]),
        };
        if essential_ended || !failures.is_empty() || !self.instances.iter().any(PlayInstance::is_running) {
            failures.extend(self.end_failed());
            return failures;
        }
        self.follow_focus(started)
    }

    /// Move the focus off a game that ended, and off one that shows no frames
    /// to one that does once more games `started`. A game that started also
    /// hears of the Game View.
    fn follow_focus(&mut self, started: bool) -> Vec<PlayInstanceError> {
        let next = self.first_to_show();
        let shows_first_frames = started && !self.focused().presents_frames() && self.instances[next].presents_frames();
        if shows_first_frames || !self.focused().is_running() {
            return self.change_focus(next);
        }
        if started { self.send_viewport() } else { Vec::new() }
    }

    /// The index of the running game `name`.
    pub(super) fn running_game(&self, name: &str) -> Result<usize, SessionPlayError> {
        if !self.session_state.is_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        let running = |game: &&PlayInstance| game.is_running();
        self.instances
            .iter()
            .position(|game| game.name() == name && running(&game))
            .ok_or_else(|| SessionPlayError::NoRunningGame {
                game: name.to_owned(),
                running: self
                    .instances
                    .iter()
                    .filter(running)
                    .map(|game| game.name().to_owned())
                    .collect(),
            })
    }

    /// Give the running game `index` the focus. The game before it lets go
    /// of every key and button and ends the text it composes, as nothing more
    /// reaches it that would.
    pub(super) fn focus(&mut self, index: usize) -> Result<(), SessionPlayError> {
        if !self.instances.get(index).is_some_and(PlayInstance::is_running) {
            return Err(SessionPlayError::NoRunningInstance(index));
        }
        if index == self.focused {
            return Ok(());
        }
        let failures = self.change_focus(index);
        self.outcome(failures)
    }

    fn change_focus(&mut self, index: usize) -> Vec<PlayInstanceError> {
        let mut failures = self.each(PlayInstance::is_running, |_, game, _| game.release_held_input());
        self.move_focus(index);
        failures.extend(self.send_viewport());
        failures.extend(self.each(
            |_| true,
            |game_index, game, game_view| {
                if game_index != index {
                    return Ok(());
                }
                game.draw_paused(game_view.frame_exporter.as_deref())
            },
        ));
        failures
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
    pub(super) fn follow_refusal(&mut self, game: &PlayInstance) {
        if game.refused_textures() {
            self.frame_exporter = None;
        }
    }
}
