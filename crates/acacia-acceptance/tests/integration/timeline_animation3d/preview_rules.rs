//! The rules a timeline's scrub preview, a 3D clip's preview and a montage's
//! keep alike, run against each. `acacia-timeline-editor`'s `session::preview`
//! lists them.

use std::path::Path;

use acacia_animation3d::{AnimationClip3D, Skeleton};
use acacia_animation3d_editor::clip_preview::ClipPreviewSnapshot;
use acacia_animation3d_editor::montage_authoring::MontageEditorSnapshot;
use acacia_animation3d_editor::session::{AnimationEditing, ClipPreviewing, MontageEditing};
use acacia_core::{Asset, AssetId};
use acacia_editor::session::EditorSession;
use acacia_timeline_editor::session::{TimelineEditing, TimelineScrub};

use crate::rig;

/// A new project with 3D animation and glTF import enabled, open.
fn project_session(project_dir: &Path) -> EditorSession {
    crate::initialize_editor_registry();
    drop(EditorSession::create_project(project_dir, None).unwrap());
    let manifest_path = project_dir.join("acacia.toml");
    let mut manifest: toml::Table =
        toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    for package in ["acacia-animation3d", "acacia-import-gltf"] {
        let package = toml::Value::from(package);
        if !enabled.contains(&package) {
            enabled.push(package);
        }
    }
    std::fs::write(&manifest_path, toml::to_string(&manifest).unwrap()).unwrap();
    EditorSession::open_project(project_dir).unwrap().0
}

/// Import a rig into the session's project. Returns its clip and skeleton.
fn import_rig(session: &mut EditorSession, project_dir: &Path, name: &str) -> (AssetId, AssetId) {
    rig::write_rig(&project_dir.join("assets"), name, 1.0);
    let imported = session.import_asset(&format!("assets/{name}.gltf"));
    assert!(imported.is_success(), "{imported:?}");
    let id_of = |kind: &str| {
        let assets = session.snapshot().assets;
        let asset = assets
            .iter()
            .find(|asset| asset.kind == kind && asset.path.contains(&format!("/{name}.")))
            .unwrap();
        asset.id.parse::<AssetId>().unwrap()
    };
    (
        id_of(AnimationClip3D::TYPE_NAME),
        id_of(Skeleton::TYPE_NAME),
    )
}

fn open_clip(session: &mut EditorSession, clip: AssetId) {
    assert!(session.select_asset(&clip.to_string()).is_success());
    session.sync_clip_preview();
}

fn preview(session: &EditorSession) -> ClipPreviewSnapshot {
    session
        .snapshot()
        .extensions
        .get::<ClipPreviewSnapshot>()
        .cloned()
        .unwrap()
}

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
        let mut session = project_session(&project_dir);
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
            Kind::Clip => snapshot
                .extensions
                .get::<ClipPreviewSnapshot>()
                .map(|preview| preview.frame.time),
            Kind::Montage => snapshot
                .extensions
                .get::<MontageEditorSnapshot>()
                .and_then(|panel| panel.preview.as_ref().ok())
                .map(|preview| preview.time),
        }
    }

    fn length(&self) -> f32 {
        match self.kind {
            Kind::Timeline => 8.0,
            Kind::Clip => 1.0,
            Kind::Montage => {
                let snapshot = self.session.snapshot();
                let panel = snapshot.extensions.get::<MontageEditorSnapshot>().unwrap();
                panel.preview.as_ref().unwrap().duration
            }
        }
    }

    fn subject(&self) -> String {
        match self.kind {
            Kind::Timeline => self.timeline.clone(),
            Kind::Clip => self.clip.to_string(),
            Kind::Montage => {
                let snapshot = self.session.snapshot();
                let panel = snapshot.extensions.get::<MontageEditorSnapshot>().unwrap();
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
    crate::initialize_editor_registry();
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
fn a_clip_preview_rewinds_when_stopped_and_stays_open() {
    let mut bench = Bench::open(Kind::Clip);
    bench.scrub(0.5);
    bench.session.stop_clip_preview();
    assert_eq!(preview(&bench.session).frame.time, 0.0);
    assert_eq!(bench.session.preview_owners().len(), 1);
}
