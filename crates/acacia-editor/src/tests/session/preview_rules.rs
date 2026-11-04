//! The rules a timeline's scrub preview, a 3D clip's preview and a montage's
//! keep alike, run against each. `session::timeline::preview` lists them.

use acacia_core::AssetId;

use super::clip_preview::{import_rig, open_clip, preview};
use super::preview_sessions::play::{FixtureBackend, play_session};
use super::*;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Timeline,
    Clip,
    Montage,
}

const KINDS: [Kind; 3] = [Kind::Timeline, Kind::Clip, Kind::Montage];

/// A project holding a rig and an eight second timeline.
struct Bench {
    temp: tempfile::TempDir,
    session: EditorSession,
    project_dir: std::path::PathBuf,
    clip: AssetId,
    timeline: String,
    kind: Kind,
}

impl Bench {
    /// The preview of `kind`, open.
    fn open(kind: Kind) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("project");
        let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
        let (clip, _) = import_rig(&mut session, &project_dir, "hero");
        let timeline = open_timeline(&mut session);
        let mut bench = Self {
            temp,
            session,
            project_dir,
            clip,
            timeline,
            kind,
        };
        match kind {
            Kind::Timeline => {
                bench.session.select_asset(&bench.timeline);
                bench.session.scrub_timeline(0.0);
            }
            Kind::Clip => open_clip(&mut bench.session, bench.clip),
            Kind::Montage => {
                let created = bench.session.create_montage("Attack", bench.clip);
                assert!(created.is_success(), "{created:?}");
            }
        }
        assert_eq!(bench.session.preview_owners().len(), 1, "{kind:?}");
        assert!(bench.time().is_some(), "{kind:?}");
        bench
    }

    fn scrub(&mut self, time: f32) {
        match self.kind {
            Kind::Timeline => {
                self.session.scrub_timeline(time);
            }
            Kind::Clip => {
                self.session.scrub_animation(time);
            }
            Kind::Montage => {
                let scrubbed = self.session.scrub_montage_preview(time);
                assert!(scrubbed.is_success(), "{scrubbed:?}");
            }
        }
    }

    fn time(&self) -> Option<f32> {
        let snapshot = self.session.snapshot();
        match self.kind {
            Kind::Timeline => snapshot.timeline_preview.map(|preview| preview.time),
            Kind::Clip => snapshot.clip_preview.map(|preview| preview.frame.time),
            Kind::Montage => snapshot
                .montage_panel
                .and_then(|panel| panel.preview.ok())
                .map(|preview| preview.time),
        }
    }

    fn length(&self) -> f32 {
        match self.kind {
            Kind::Timeline => 8.0,
            Kind::Clip => 1.0,
            Kind::Montage => {
                let panel = self.session.snapshot().montage_panel.unwrap();
                panel.preview.unwrap().duration
            }
        }
    }

    fn subject(&self) -> String {
        match self.kind {
            Kind::Timeline => self.timeline.clone(),
            Kind::Clip => self.clip.to_string(),
            Kind::Montage => {
                let panel = self.session.snapshot().montage_panel.unwrap();
                panel.asset_id.to_string()
            }
        }
    }

    /// Every file under `assets`, by path.
    fn sources(&self) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let mut pending = vec![self.project_dir.join("assets")];
        let mut files = Vec::new();
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    files.push((path, bytes));
                }
            }
        }
        files.sort();
        files
    }

    fn reimport(&mut self) {
        let reimported = match self.kind {
            Kind::Clip => self
                .session
                .import_asset_with_options("assets/hero.gltf", true),
            Kind::Timeline | Kind::Montage => {
                let subject = self.subject();
                self.session.reimport_asset(&subject)
            }
        };
        assert!(reimported.is_success(), "{:?}: {reimported:?}", self.kind);
    }

    fn remove_subject(&mut self) {
        let subject = match self.kind {
            Kind::Clip => {
                let assets = self.session.snapshot().assets;
                let file = assets.iter().find(|asset| asset.path == "assets/hero.gltf");
                file.unwrap().id.clone()
            }
            Kind::Timeline | Kind::Montage => self.subject(),
        };
        let deleted = self.session.delete_asset(&subject);
        assert!(deleted.is_success(), "{:?}: {deleted:?}", self.kind);
    }

    /// What the panel does when it stops looking at the subject.
    fn leave(&mut self) {
        match self.kind {
            Kind::Timeline => self.session.stop_timeline_preview(),
            Kind::Clip => {
                self.session.select_asset(&self.timeline);
                self.session.sync_clip_preview();
            }
            Kind::Montage => {
                let closed = self.session.close_montage(true);
                assert!(closed.is_success(), "{closed:?}");
            }
        }
    }
}

fn open_timeline(session: &mut EditorSession) -> String {
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    let path = path.unwrap();
    let assets = session.snapshot().assets;
    let asset = assets.into_iter().find(|asset| asset.path == path).unwrap();
    assert!(session.select_asset(&asset.id).is_success());
    asset.id
}

#[test]
fn time_stays_within_the_subject() {
    for kind in KINDS {
        let mut bench = Bench::open(kind);
        bench.scrub(bench.length() / 2.0);
        assert_eq!(bench.time(), Some(bench.length() / 2.0), "{kind:?}");
        bench.scrub(100.0);
        assert_eq!(bench.time(), Some(bench.length()), "{kind:?}");
        bench.scrub(-1.0);
        assert_eq!(bench.time(), Some(0.0), "{kind:?}");
    }
}

#[test]
fn nothing_a_preview_does_writes_its_source() {
    for kind in KINDS {
        let mut bench = Bench::open(kind);
        let before = bench.sources();
        bench.scrub(0.25);
        bench.scrub(0.75);
        assert_eq!(bench.sources(), before, "{kind:?}");
        bench.leave();
        assert_eq!(bench.sources(), before, "{kind:?}");
    }
}

#[test]
fn the_time_and_the_owner_survive_a_reimport() {
    for kind in KINDS {
        let mut bench = Bench::open(kind);
        let owners = bench.session.preview_owners();
        bench.scrub(0.25);
        bench.reimport();
        assert_eq!(bench.time(), Some(0.25), "{kind:?}");
        assert_eq!(bench.session.preview_owners(), owners, "{kind:?}");
    }
}

#[test]
fn a_preview_ends_with_its_project() {
    for kind in KINDS {
        let mut bench = Bench::open(kind);
        bench.scrub(0.25);
        let other = bench.temp.path().join("other");
        EditorSession::create_project(&other, None).unwrap();
        bench.session.replace_project(&other).unwrap();
        assert!(bench.session.preview_owners().is_empty(), "{kind:?}");
        assert_eq!(bench.time(), None, "{kind:?}");
    }
}

#[test]
fn a_preview_ends_with_its_subject() {
    for kind in KINDS {
        let mut bench = Bench::open(kind);
        bench.scrub(0.25);
        bench.remove_subject();
        assert!(bench.session.preview_owners().is_empty(), "{kind:?}");
        assert_eq!(bench.time(), None, "{kind:?}");
    }
}

#[test]
fn a_preview_ends_when_its_panel_leaves_it() {
    for kind in KINDS {
        let mut bench = Bench::open(kind);
        bench.scrub(0.25);
        bench.leave();
        assert!(bench.session.preview_owners().is_empty(), "{kind:?}");
        assert_eq!(bench.time(), None, "{kind:?}");
    }
}

#[test]
fn a_timeline_preview_gives_way_to_play_and_none_opens_during_it() {
    let (_temp, mut session) = play_session(FixtureBackend::default());
    open_timeline(&mut session);
    session.scrub_timeline(2.0);
    assert_eq!(session.snapshot().timeline_preview.unwrap().time, 2.0);

    session.enter_play_mode().unwrap();
    assert!(session.preview_owners().is_empty());
    assert_eq!(session.snapshot().timeline_preview, None);
    session.scrub_timeline(3.0);
    assert!(session.preview_owners().is_empty(), "Play owns the world");

    session.exit_play_mode().unwrap();
    assert_eq!(
        session.snapshot().timeline_preview,
        None,
        "it needs a new scrub"
    );
    session.scrub_timeline(3.0);
    assert_eq!(session.snapshot().timeline_preview.unwrap().time, 3.0);
}

#[test]
fn a_clip_preview_rewinds_when_stopped_and_stays_open() {
    let mut bench = Bench::open(Kind::Clip);
    bench.scrub(0.5);
    bench.session.stop_clip_preview();
    assert_eq!(preview(&bench.session).frame.time, 0.0);
    assert_eq!(bench.session.preview_owners().len(), 1);
}
