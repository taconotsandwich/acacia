//! Scene timeline audio in the running editor: an audio track picked, added, given
//! a sound through the asset picker and a fade, scrubbed, undone, saved and
//! reopened. No test here opens a device: the scrub renders by hand, and its status
//! says what came out and what it still holds.

use std::path::Path;
use std::time::{Duration, Instant};

use acacia_audio_media_editor::timeline::{ScrubStatus, scrub_status};
use acacia_audio_session_editor::output::{PreviewOutput, set_preview_output};
use acacia_editor::presentation::{inspector::InspectorRow, options::reference_options};
use acacia_editor::state::TimelinePanelView;
use acacia_editor_host::managed_editor::fixture::managed_editor_dir;
use acacia_timeline_editor::session::TimelineEditing;

use crate::audio_documents::{import_project, linked_editor, wav_of};
use crate::*;

const SOUND: &str = "assets/cue.wav";
const RATE: u32 = 48_000;
/// When the cue's tone starts. A grain from the silence before it cannot reach it.
const TONE_AT: u32 = 4;
/// Long enough that the clip reaches the tone, on a ruler that is eight seconds long.
const CLIP_SECONDS: f64 = 6.0;
const IN_THE_SILENCE: f32 = 1.0;
const IN_THE_TONE: f32 = 4.5;
const PATIENCE: Duration = Duration::from_secs(20);
const ROW_HEIGHT: f32 = 26.0;

/// Four seconds of silence, then a second of steady level.
fn cue() -> Vec<u8> {
    const HEADER: usize = 44;
    let mut wav = wav_of(RATE * (TONE_AT + 1));
    let tone = HEADER + (RATE * TONE_AT) as usize * 2;
    for sample in wav[tone..].as_chunks_mut::<2>().0 {
        sample.copy_from_slice(&8_192i16.to_le_bytes());
    }
    wav
}

/// A new project with the audio and timeline packages on, the cue imported and an
/// empty timeline, and that timeline's path. A scrub previews into the project's
/// world, so it needs the one a new project starts with.
fn create_project(root: &Path) -> String {
    crate::initialize_editor_registry();
    acacia_editor::session::EditorSession::create_project(root, None).unwrap();
    let manifest_path = root.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    for package in ["acacia-audio", "acacia-timeline"] {
        if !enabled.iter().any(|on| on.as_str() == Some(package)) {
            enabled.push(package);
        }
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join(SOUND), cue()).unwrap();
    import_project(root);
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    path.unwrap()
}

struct Editor {
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
}

impl Editor {
    /// The editor on the project at `root`, showing the timeline at `path`, with
    /// the audio package's code loaded and rendering by hand.
    fn open(root: &Path, path: &str) -> Self {
        crate::initialize_editor_registry();
        let _managed_editor = managed_editor_dir();
        let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
        let id = asset_id(&session.snapshot(), path);
        assert!(session.select_asset(&id).is_success());
        let (mut app, thread, entity) = linked_editor(session);
        thread
            .handle()
            .with_services(|services| {
                set_preview_output(PreviewOutput::Manual);
                services
                    .reload_extensions(None)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        asset_preview::show(&mut app, "assets", "timeline");
        run_until_idle(&mut app);
        Self {
            app,
            thread,
            entity,
        }
    }

    fn close(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }

    fn panel(&self) -> TimelinePanelView {
        self.thread
            .handle()
            .read()
            .snapshot
            .timeline_panel
            .clone()
            .unwrap()
    }

    fn click(&mut self, id: &str) {
        let at = menus::point(&self.app, self.entity, id, None);
        click_at(&mut self.app, at);
    }

    fn click_element(&mut self, element: acacia_ui_api::UiElementId) {
        let at = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let rect =
                acacia_ui_mount::presentation_element_rect(&self.app.world, document, element)
                    .unwrap();
            [
                rect.x + rect.width.get() / 2.0,
                rect.y + rect.height.get() / 2.0,
            ]
        };
        click_at(&mut self.app, at);
    }

    fn menu_command(&mut self, menu: &str, item: &str) {
        menus::open(&mut self.app, self.entity, menu);
        let at = menus::point(&self.app, self.entity, menu, Some(item));
        click_at(&mut self.app, at);
    }

    fn collection_item(&self, view: &str, key: &str, local: &str) -> acacia_ui_api::UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .collection_item_handle(
                document.element_handle(view).unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(key.into()),
                local,
            )
            .unwrap()
    }

    /// The text the element `id` shows.
    fn text(&self, id: &str) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_text(document, document.element_handle(id).unwrap()).unwrap()
    }

    /// Pick the Audio track type and add a track of it with one clip.
    fn add_audio_clip(&mut self) {
        let offered = self.panel().track_types;
        assert!(offered.iter().any(|ty| ty == "Audio"), "{offered:?}");
        for _ in 0..offered.len() {
            if self.text("timeline-track-type") == "Audio" {
                break;
            }
            self.click("timeline-track-type-next");
        }
        assert_eq!(self.text("timeline-track-type"), "Audio");
        self.click("timeline-add-track");
        self.click("timeline-add-clip");
        run_until_idle(&mut self.app);
    }

    /// The label the lane shows on its first clip.
    fn clip_label(&mut self) -> String {
        run_until_idle(&mut self.app);
        let view = self.panel();
        let clip = &view.clips[0];
        let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
        let body = self.collection_item("timeline-clips", &key, "timeline-clip-body");
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_text(document, body).unwrap()
    }

    /// The inspector's row for a field of the first clip, and where it sits.
    fn row(&self, field: &str) -> (usize, InspectorRow) {
        let view = self.panel();
        let clip = &view.clips[0];
        let key = format!("tracks[{}].clips[{}].{field}", clip.track_id, clip.id);
        let rows = fields::panel(&self.thread).rows;
        let index = rows
            .iter()
            .position(|row| row.field_key == key)
            .unwrap_or_else(|| panic!("no row {key}: {rows:?}"));
        (index, rows[index].clone())
    }

    /// Open the sound's picker, see what it offers, and choose `sound`.
    fn pick_sound(&mut self, sound: &str) {
        let (index, row) = self.row("sound");
        fields::scroll(&mut self.app, self.entity, index as f32 * ROW_HEIGHT);
        let picker = fields::element(&self.app, self.entity, &row, "field-picker");
        self.click_element(picker);

        let snapshot = self.thread.handle().read().snapshot;
        let options =
            reference_options(&snapshot, "asset", &row.asset_type, "", &Default::default());
        let offered: Vec<&str> = options
            .iter()
            .filter(|option| !option.is_folder && !option.value.is_empty())
            .map(|option| option.value.as_str())
            .collect();
        assert_eq!(
            offered,
            [sound],
            "Only the sound in the project is on offer"
        );

        let key = format!("value\n{sound}");
        let option = self.collection_item("field-options", &key, "field-option");
        self.click_element(option);
        run_until_idle(&mut self.app);
    }

    /// Type `value` over a row and commit it, as a person would.
    fn edit_row(&mut self, field: &str, value: &str) {
        let (index, row) = self.row(field);
        fields::scroll(&mut self.app, self.entity, index as f32 * ROW_HEIGHT);
        let input = fields::element(&self.app, self.entity, &row, "field-value");
        self.click_element(input);
        let app = &mut self.app;
        viewport::keys(app, &[("End", true), ("End", false)]);
        viewport::keys(
            app,
            &[
                ("ShiftLeft", true),
                ("Home", true),
                ("Home", false),
                ("ShiftLeft", false),
            ],
        );
        let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
                value.into(),
            )),
        });
        app.update();
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(app);
        viewport::keys(app, &[("Enter", true), ("Enter", false)]);
        run_until_idle(app);
    }

    /// Press the ruler at `time` and let go.
    fn scrub(&mut self, time: f32) {
        let at = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let ruler = document.element_handle("timeline-ruler").unwrap();
            let rect = acacia_ui_mount::presentation_element_rect(&self.app.world, document, ruler)
                .unwrap();
            let scale = (rect.width.get() - 196.0) / 8.0;
            [
                rect.x + 186.0 + time * scale,
                rect.y + rect.height.get() / 2.0,
            ]
        };
        pointer_frame(&mut self.app, at, true);
        run_until_idle(&mut self.app);
        pointer_frame(&mut self.app, at, false);
        run_until_idle(&mut self.app);
        let playhead = self
            .thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .playhead;
        assert!((playhead - time).abs() < 0.01, "{playhead} is not {time}");
    }

    fn status(&self) -> ScrubStatus {
        self.thread
            .handle()
            .with_services(|_| scrub_status())
            .unwrap()
    }

    /// Scrub to `time` after prior auditions finish, then hear its own grain.
    fn hear(&mut self, time: f32) -> ScrubStatus {
        let previous = self.wait_for_grains(self.status().grains);
        self.scrub(time);
        self.wait_for_grains(previous.grains + 1)
    }

    fn wait_for_grains(&self, grains: u64) -> ScrubStatus {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let status = self.status();
            if status.grains >= grains && status.is_idle() {
                return status;
            }
            assert!(Instant::now() < deadline, "Never played: {status:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn asset_id(snapshot: &acacia_editor::state::EditorPanelSnapshot, path: &str) -> String {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap_or_else(|| panic!("{path} was not imported"))
        .id
        .clone()
}

/// The first clip of the first track, as the document on disk has it.
fn clip_on_disk(source: &Path) -> toml_edit::Table {
    let document = std::fs::read_to_string(source)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    document["tracks"][0]["clips"][0]
        .as_table()
        .unwrap()
        .clone()
}

#[test]
fn an_audio_clip_goes_from_the_picker_to_a_reopened_project() {
    let _turn = managed_session_turn();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("timeline");
    let path = create_project(&root);
    let source = root.join(&path);
    let mut editor = Editor::open(&root, &path);
    let sound = asset_id(&editor.thread.handle().read().snapshot, SOUND);

    // A new clip has the key the runtime's loader requires and nothing to play.
    editor.add_audio_clip();
    let view = editor.panel();
    assert_eq!(view.tracks[0].type_name, "Audio");
    assert_eq!(view.clips[0].track_id, view.tracks[0].id);
    assert_eq!(clip_on_disk(&source)["sound"].as_str(), Some(""));
    assert_eq!(editor.clip_label(), "No sound");

    let (asset, track, clip) = (
        view.asset_id.clone(),
        view.clips[0].track_id.clone(),
        view.clips[0].id.clone(),
    );
    let trimmed = editor
        .thread
        .handle()
        .with_session(move |session| {
            session.timeline_trim_clip(&asset, &track, &clip, 0.0, CLIP_SECONDS)
        })
        .unwrap();
    assert!(trimmed.is_success(), "{trimmed:?}");
    run_until_idle(&mut editor.app);
    let no_sound = std::fs::read(&source).unwrap();

    // With no sound there is nothing to hear, and no thread to hear it with.
    editor.scrub(IN_THE_TONE);
    assert_eq!(editor.status(), ScrubStatus::default());

    // The picker offers the project's sounds, and the choice lands on disk.
    editor.pick_sound(&sound);
    assert_eq!(editor.row("sound").1.raw_value, sound);
    assert_eq!(
        clip_on_disk(&source)["sound"].as_str(),
        Some(sound.as_str())
    );
    assert_eq!(editor.clip_label(), "cue");
    let picked = std::fs::read(&source).unwrap();

    // The fade takes seconds, and refuses what is not.
    editor.edit_row("fade_out", "0.25");
    assert_eq!(editor.row("fade_out").1.value, "0.25");
    assert_eq!(clip_on_disk(&source)["fade_out"].as_float(), Some(0.25));
    let faded = std::fs::read(&source).unwrap();
    editor.edit_row("fade_out", "-1");
    assert_eq!(editor.row("fade_out").1.value, "0.25");
    assert_eq!(
        std::fs::read(&source).unwrap(),
        faded,
        "A refusal writes nothing"
    );
    // Escape leaves the field, whose menu offers no Undo of the project's.
    viewport::keys(&mut editor.app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut editor.app);
    assert_eq!(
        editor
            .app
            .world
            .resource::<acacia_ui_mount::UiDocumentStore>()
            .get(editor.entity)
            .unwrap()
            .focused_node,
        None
    );

    // A scrub sounds the place under the playhead and writes nothing: silence at the
    // start of the cue, its tone further in, and each time it lets go of everything.
    let silent = editor.hear(IN_THE_SILENCE);
    assert_eq!(silent.message, None);
    assert!(silent.rendered_frames > 0, "{silent:?}");
    assert_eq!(silent.peak, 0.0, "{silent:?}");
    let loud = editor.hear(IN_THE_TONE);
    assert_eq!(loud.message, None);
    assert!(loud.rendered_frames > silent.rendered_frames, "{loud:?}");
    assert!(loud.peak > 0.0, "{loud:?}");
    assert_eq!(loud.workers, 1);
    assert_eq!(std::fs::read(&source).unwrap(), faded);

    // Undo and redo take the fade and the sound back and forth.
    editor.menu_command("menu-edit", "undo");
    assert_eq!(std::fs::read(&source).unwrap(), picked);
    assert_eq!(editor.row("fade_out").1.value, "0");
    editor.menu_command("menu-edit", "undo");
    assert_eq!(std::fs::read(&source).unwrap(), no_sound);
    assert_eq!(editor.clip_label(), "No sound");
    editor.menu_command("menu-edit", "redo");
    editor.menu_command("menu-edit", "redo");
    assert_eq!(std::fs::read(&source).unwrap(), faded);
    assert_eq!(editor.clip_label(), "cue");

    // Reloading the package's code lets go of the worker too.
    editor
        .thread
        .handle()
        .with_services(|services| {
            services
                .reload_extensions(None)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    run_until_idle(&mut editor.app);
    let reloaded = editor.status();
    assert_eq!(reloaded.workers, 0, "{reloaded:?}");
    assert!(reloaded.is_idle(), "{reloaded:?}");
    assert!(editor.hear(IN_THE_TONE + 0.25).peak > 0.0);

    // Saving leaves the document as edited, and reopening reads all of it back.
    editor.menu_command("menu-file", "save");
    assert_eq!(std::fs::read(&source).unwrap(), faded);
    editor.close();

    let mut editor = Editor::open(&root, &path);
    assert_eq!(editor.panel().tracks[0].type_name, "Audio");
    assert_eq!(editor.clip_label(), "cue");
    assert_eq!(editor.row("sound").1.raw_value, sound);
    assert_eq!(editor.row("fade_out").1.value, "0.25");
    assert_eq!(std::fs::read(&source).unwrap(), faded);
    let reopened = editor.hear(IN_THE_TONE);
    assert!(reopened.peak > 0.0, "{reopened:?}");
    editor.close();
}
