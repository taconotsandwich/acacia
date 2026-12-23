#[cfg(test)]
pub(crate) mod arena_project;
pub mod editor_events;
#[cfg(test)]
pub(crate) mod games;
pub mod managed_editor;
#[cfg(test)]
pub(crate) mod route_runner;
pub mod script_builds;
pub mod world_view;

/// The builtin descriptor manifest with the 3D renderer's camera named in
/// it, for tools that target the camera in a host without its package.
pub fn builtin_manifest_with_camera_3d() -> acacia_api_manifest::DescriptorManifest {
    let mut manifest = acacia_editor_manifest::build_builtin_manifest().unwrap();
    manifest.components.push(acacia_api_desc::ComponentDescriptor::new(
        acacia_api_desc::DescriptorKey::new("acacia.render3d.Camera3D").unwrap(),
        "Camera3D",
        acacia_api_desc::ComponentDimension::Requires3D,
    ));
    manifest
}
