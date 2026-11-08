    #[test]
    fn camera_convergence_combines_its_outputs_and_excludes_other_cameras() {
        use acacia_render::{
            CameraSourceKind, FrameTargetKind, RenderConvergence, ViewHistoryStore, ViewKey,
            ViewShape, ViewTarget,
        };
        reset_dispatch_state();
        let mut world = setup_world();
        enter_world(&mut world, |scope| {
            let entity = acacia_entity_create();
            let camera = acacia_core::Entity::from(entity);
            let read = || {
                let mut converged = MaybeUninit::new(255);
                let status = acacia_camera3d_get_convergence(entity, Some(&mut converged));
                // SAFETY: the slot starts initialized and the export only stores whole values.
                (status, unsafe { converged.assume_init() })
            };
            assert_eq!(read().0, StatusCode::ComponentNotFound);
            assert_eq!(
                acacia_camera3d_get_convergence(entity, None),
                StatusCode::InvalidArgument
            );
            scope.with_mut(|world| {
                world.add_component(camera, acacia_render3d::Camera3D::default())
            });
            assert_eq!(read(), (StatusCode::Ok, 1));
            let other = scope.with_mut(|world| world.spawn());
            let mut store = ViewHistoryStore::default();
            let mut pool = acacia_gpu::TexturePool::new();
            let shape = ViewShape {
                render_size: (64, 64),
                output_size: (64, 64),
                renderer: None,
            };
            let key = |camera, target| ViewKey {
                camera: Some(camera),
                kind: Some(CameraSourceKind::Camera3D),
                target,
            };
            let first = key(camera, ViewTarget::Frame(FrameTargetKind::GameView));
            let second = key(camera, ViewTarget::Texture(1));
            store.begin(first, shape, None, &mut pool);
            let history = store.begin(second, shape, None, &mut pool);
            let convergence = history.state().get_or_default::<RenderConvergence>();
            convergence.request_frames(4);
            let unrelated = store.begin(key(other, ViewTarget::Texture(2)), shape, None, &mut pool);
            unrelated
                .state()
                .get_or_default::<RenderConvergence>()
                .request_frames(100);
            scope.with_mut(|world| world.insert_resource(store));
            assert_eq!(read(), (StatusCode::Ok, 0));
            scope.with_mut(|world| {
                world
                    .resource_mut::<ViewHistoryStore>()
                    .begin(second, shape, None, &mut pool)
            });
            assert_eq!(read(), (StatusCode::Ok, 1));
            scope.with_mut(|world| {
                assert!(world.resource::<ViewHistoryStore>().needs_more_frames())
            });
        })
        .expect("no world is bound");
    }
