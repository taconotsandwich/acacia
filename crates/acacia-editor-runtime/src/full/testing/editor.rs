use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};
use acacia_test::{native::EditorRouteCallback, FailureKind, TestFailure};

#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(super) mod viewport;

pub(super) struct EditorTestHost {
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    viewport: Option<Rc<RefCell<viewport::EditorViewport>>>,
    session: Rc<RefCell<EditorSession>>,
    // Drop the session before removing the project it owns.
    _project: tempfile::TempDir,
}

thread_local! {
    static MANAGED_HOST: RefCell<Option<Rc<RefCell<EditorSession>>>> = const { RefCell::new(None) };
    static RESPONSE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

impl EditorTestHost {
    pub(super) fn open(root: &Path, fixture: &str) -> Result<Self, TestFailure> {
        let source = validate_fixture(root, fixture)?;
        let project = tempfile::Builder::new()
            .prefix("acacia-editor-test-")
            .tempdir()
            .map_err(setup)?;
        if project.path().starts_with(&source) {
            return Err(setup(
                "editor fixture copy must be outside the source project",
            ));
        }
        copy_project(&source, project.path())?;
        let (session, _) = EditorSession::open_project(project.path()).map_err(setup)?;
        let mut session = session.with_settings_categories(
            acacia_editor_manifest::project_settings_metadata()
                .into_iter()
                .map(
                    |metadata| acacia_editor::settings_fields::SettingsCategory {
                        scope: metadata.scope,
                        key: metadata.key.into(),
                        label: metadata.label.into(),
                        schema: metadata.schema,
                        type_name: metadata.type_name.map(str::to_owned),
                    },
                )
                .collect(),
        );
        session.set_component_manifest_resolver(
            acacia_editor_manifest::build_project_component_manifest,
        );
        session.set_component_manifest(
            acacia_editor_manifest::build_project_component_manifest(project.path())
                .map_err(setup)?,
        );
        let session = Rc::new(RefCell::new(session));
        MANAGED_HOST.with(|current| {
            let mut current = current.borrow_mut();
            if current.is_some() {
                return Err(setup("an editor test session is already installed"));
            }
            *current = Some(session.clone());
            Ok(())
        })?;
        Ok(Self {
            #[cfg(feature = "editor-package-acacia-rendering3d")]
            viewport: None,
            session,
            _project: project,
        })
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(super) fn install_viewport(
        &mut self,
        width: u32,
        height: u32,
        adapter: Option<acacia_test::TestGpuAdapter>,
    ) -> Result<std::rc::Weak<RefCell<viewport::EditorViewport>>, TestFailure> {
        let viewport = Rc::new(RefCell::new(viewport::EditorViewport::new(
            self.session.clone(),
            width,
            height,
            adapter,
        )?));
        let target = Rc::downgrade(&viewport);
        self.viewport = Some(viewport);
        Ok(target)
    }

    pub(super) fn native_callback(&self) -> EditorRouteCallback {
        let session = self.session.clone();
        Rc::new(move |api, arguments| {
            let request =
                serde_json::from_value(serde_json::json!({ "api": api, "arguments": arguments }))
                    .map_err(|error| {
                    TestFailure::assertion(format!("invalid editor route arguments: {error}"))
                })?;
            let response = dispatch(&session, request);
            if let Some(error) = response.error {
                let kind = if error.kind == EditorHostErrorKind::MissingRoute {
                    FailureKind::Capability
                } else {
                    FailureKind::Assertion
                };
                return Err(TestFailure::new(kind, error.message));
            }
            serde_json::to_value(response.value).map_err(setup)
        })
    }

    pub(super) fn managed_callback(&self) -> usize {
        dispatch_managed as *const () as usize
    }
}

impl Drop for EditorTestHost {
    fn drop(&mut self) {
        MANAGED_HOST.with(|current| {
            let mut current = current.borrow_mut();
            if current
                .as_ref()
                .is_some_and(|session| Rc::ptr_eq(session, &self.session))
            {
                *current = None;
            }
        });
        RESPONSE.with(|response| response.borrow_mut().clear());
    }
}

pub(super) fn validate_fixture(root: &Path, fixture: &str) -> Result<PathBuf, TestFailure> {
    if fixture.is_empty() {
        return Err(setup(
            "Editor tests require a project folder fixture containing acacia.toml",
        ));
    }
    let root = root.canonicalize().map_err(setup)?;
    let source = root.join(fixture).canonicalize().map_err(setup)?;
    if !source.starts_with(&root) || !source.is_dir() || !source.join("acacia.toml").is_file() {
        return Err(setup("Editor fixture must be a project folder inside the test project, containing acacia.toml"));
    }
    acacia_project::manifest::ProjectManifest::load(&source).map_err(setup)?;
    Ok(source)
}

fn copy_project(source: &Path, destination: &Path) -> Result<(), TestFailure> {
    std::fs::create_dir_all(destination).map_err(setup)?;
    for entry in std::fs::read_dir(source).map_err(setup)? {
        let entry = entry.map_err(setup)?;
        let name = entry.file_name();
        if matches!(
            name.to_str(),
            Some(".git" | "caches" | ".cache" | "target" | "builds" | "bin" | "obj")
        ) {
            continue;
        }
        let kind = entry.file_type().map_err(setup)?;
        let target = destination.join(&name);
        if kind.is_symlink() {
            return Err(setup(format!(
                "Editor fixture cannot contain symbolic links: {}",
                entry.path().display()
            )));
        } else if kind.is_dir() {
            copy_project(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), target).map_err(setup)?;
        } else {
            return Err(setup(format!(
                "Editor fixture contains an unsupported file: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn dispatch(session: &RefCell<EditorSession>, request: EditorHostRequest) -> EditorHostResponse {
    use acacia_editor_protocol::routes::api;
    if matches!(
        request.api.as_str(),
        api::BUILD_BUILD_SCRIPTS
            | api::BUILD_BUILD_PLAYER
            | api::EDITOR_APPLICATION_REPAINT_ALL
            | api::LAUNCHER_LAUNCHER_OPEN_PROJECT
            | api::LAUNCHER_LAUNCHER_CREATE_PROJECT
            | api::LAUNCHER_LAUNCHER_REGISTER_EXISTING_PROJECT
            | api::LAUNCHER_LAUNCHER_REMOVE_RECENT_PROJECT
    ) {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!(
                "{} requires an editor shell capability unavailable in the authoring test host",
                request.api
            ),
        );
    }
    if acacia_editor_protocol::routes::route_spec(&request.api).is_some_and(|spec| {
        spec.requirements
            .contains(&acacia_editor_protocol::routes::RouteRequirement::RuntimeBackend)
    }) {
        return EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!(
                "{} requires a Play backend unavailable in the authoring test host",
                request.api
            ),
        );
    }
    match session.try_borrow_mut() {
        Ok(mut session) => EditorHost::new().dispatch(&mut session, request),
        Err(_) => EditorHostResponse::error(
            EditorHostErrorKind::State,
            "editor route dispatch cannot be reentered",
        ),
    }
}

// Same cached UTF8 ABI as the managed testing dispatcher: mutations execute
// exactly once, and a null-request call only copies the retained response.
unsafe extern "C" fn dispatch_managed(
    request: *const u8,
    length: i32,
    output: *mut u8,
    capacity: i32,
) -> i32 {
    if length < 0
        || capacity < 0
        || (length > 0 && request.is_null())
        || (capacity > 0 && output.is_null())
    {
        return -1;
    }
    std::panic::catch_unwind(|| {
        if length > 0 {
            let bytes = unsafe { std::slice::from_raw_parts(request, length as usize) };
            let response = match serde_json::from_slice::<EditorHostRequest>(bytes) {
                Ok(request) => MANAGED_HOST.with(|current| {
                    let session = current.borrow().clone();
                    match session {
                        Some(session) => dispatch(&session, request),
                        None => EditorHostResponse::error(
                            EditorHostErrorKind::MissingRoute,
                            "editor test session is not installed on this thread",
                        ),
                    }
                }),
                Err(error) => EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    error.to_string(),
                ),
            };
            RESPONSE.with(|cache| {
                *cache.borrow_mut() =
                    acacia_editor_protocol::encode_response_or_fallback(&response).into_bytes()
            });
        }
        RESPONSE.with(|cache| {
            let cache = cache.borrow();
            if cache.is_empty() {
                return -2;
            }
            let Ok(required) = i32::try_from(cache.len()) else {
                return -3;
            };
            if capacity >= required {
                unsafe {
                    std::ptr::copy_nonoverlapping(cache.as_ptr(), output, cache.len());
                }
            }
            required
        })
    })
    .unwrap_or(-3)
}

fn setup(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Setup, error.to_string())
}

#[cfg(test)]
#[path = "../../tests/full/testing/editor.rs"]
mod tests;
