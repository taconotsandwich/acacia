#![cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-tweening",
    feature = "editor-package-acacia-rendering3d",
    feature = "test-support"
))]

use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::{
    tween_preview::{TweenPreviewBinding, TweenPreviewTarget},
    viewport::ViewportRenderer,
};
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeMarker, TransformData3D};
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;
use acacia_tween::{TweenBinding, TweenClip, TweenTarget, TweenValueKind};
use glam::Vec4;

#[test]
fn native_preview_reaches_rendered_pixels_without_changing_authored_values() {
    let mut renderer = ViewportRenderer::new(32, 32);
    assert!(
        renderer.gpu_ready(),
        "viewport preview test requires a GPU adapter"
    );
    let node = uuid::Uuid::new_v4();
    let scene = NodeFile {
        header: NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "Preview".into(),
            format_version: 1,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id: node,
            name: "Camera".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D {
                position: [0.; 3],
                rotation: [0., 0., 0., 1.],
                scale: [1.; 3],
            }),
            transform_2d: None,
            components: Default::default(),
            scripts: Default::default(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    renderer.reload_runtime_world(&scene).unwrap();
    let world = &mut renderer.app_mut().world;
    let mut nodes = Vec::new();
    world.for_each_component::<acacia_ecs::LocalTransform3D>(
        acacia_ecs::IncludeInactive,
        |entity, _| {
            if world.get_component::<NodeMarker>(entity).is_some() {
                nodes.push(entity);
            }
        },
    );
    assert_eq!(nodes.len(), 1);
    let camera = nodes[0];
    let red = Vec4::new(1., 0., 0., 1.);
    let green = Vec4::new(0., 1., 0., 1.);
    world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: red.to_array(),
            ..Default::default()
        },
    );
    TweenBinding::<Vec4>::register_native::<Camera3D>(
        world,
        "clear_color",
        std::mem::offset_of!(Camera3D, clear_color) as u32,
        |camera| Vec4::from_array(camera.clear_color),
        |camera, color| camera.clear_color = color.to_array(),
    )
    .unwrap();
    let clip = TweenClip::from_to(
        TweenTarget::<Vec4>::named("color").unwrap(),
        red,
        green,
        1.,
        Default::default(),
    )
    .unwrap();
    let bindings = [TweenPreviewBinding {
        name: "color".into(),
        node_id: node.to_string(),
        target: TweenPreviewTarget::Component {
            component: "Camera3D".into(),
            field: "clear_color".into(),
            kind: TweenValueKind::Vector4,
        },
    }];
    renderer.set_tween_preview(&clip, &bindings, 1.).unwrap();
    assert!(
        renderer
            .set_tween_preview(&clip, &bindings, f64::NAN)
            .is_err()
    );
    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            Duration::from_secs(10),
        )
        .unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[1] > pixel[0]),
        "native preview must reach the rendered frame"
    );
    assert_eq!(
        renderer
            .app_mut()
            .world
            .get_component::<Camera3D>(camera)
            .unwrap()
            .clear_color,
        red.to_array()
    );
    assert!(renderer.clear_tween_preview());
    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            Duration::from_secs(10),
        )
        .unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[0] > pixel[1]),
        "ending preview must restore the rendered frame"
    );
    renderer.set_tween_preview(&clip, &bindings, 0.5).unwrap();
    renderer.reload_runtime_world(&scene).unwrap();
    assert!(
        !renderer.clear_tween_preview(),
        "world reload must discard resolved entities"
    );
}
