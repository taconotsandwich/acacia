use acacia_asset::RuntimeRole;
use acacia_editor::session::EditorSession;

/// The child processes a build, or a check of the builds, is about.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BuildRoles {
    pub client: bool,
    pub server: bool,
}

impl BuildRoles {
    pub const CLIENT: Self = Self {
        client: true,
        server: false,
    };
    pub const SERVER: Self = Self {
        client: false,
        server: true,
    };
    pub const BOTH: Self = Self {
        client: true,
        server: true,
    };

    /// The roles whose scripts are in use, which a script build covers: the
    /// client's, since the editor itself holds those, and that of each game of
    /// Play that runs or waits to start.
    pub fn in_use(session: &EditorSession) -> Self {
        let games = session.play_instances();
        let running = games.iter().filter(|game| game.state.is_active());
        Self::CLIENT.with(running.map(|game| game.role).collect())
    }

    pub fn any(self) -> bool {
        self.client || self.server
    }

    /// Each role in the order it is built: the client's first, since the
    /// editor itself holds what that one makes.
    pub fn iter(self) -> impl Iterator<Item = RuntimeRole> {
        let client = self.client.then_some(RuntimeRole::Client);
        let server = self.server.then_some(RuntimeRole::Server);
        client.into_iter().chain(server)
    }

    /// Whether every role of `other` is one of these.
    pub fn covers(self, other: Self) -> bool {
        !other.without(self).any()
    }

    pub fn with(self, other: Self) -> Self {
        Self {
            client: self.client || other.client,
            server: self.server || other.server,
        }
    }

    pub fn without(self, other: Self) -> Self {
        Self {
            client: self.client && !other.client,
            server: self.server && !other.server,
        }
    }
}

impl From<RuntimeRole> for BuildRoles {
    fn from(role: RuntimeRole) -> Self {
        match role {
            RuntimeRole::Client => Self::CLIENT,
            RuntimeRole::Server => Self::SERVER,
        }
    }
}

impl FromIterator<RuntimeRole> for BuildRoles {
    fn from_iter<I: IntoIterator<Item = RuntimeRole>>(roles: I) -> Self {
        roles
            .into_iter()
            .fold(Self::default(), |all, role| all.with(role.into()))
    }
}

#[cfg(test)]
#[path = "../tests/builds/roles.rs"]
mod tests;
