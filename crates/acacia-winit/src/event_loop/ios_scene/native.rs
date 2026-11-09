use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, Message, define_class};
use objc2_foundation::{NSObject, NSObjectProtocol};
use objc2_ui_kit::{
    UICoordinateSpace, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView,
    UIWindow, UIWindowScene, UIWindowSceneDelegate, UIWindowSceneSessionRoleApplication,
};
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::super::AcaciaEvent;
use super::SceneState;

#[derive(Default)]
struct Host {
    proxy: Option<EventLoopProxy<AcaciaEvent>>,
    scene: Option<Retained<UIWindowScene>>,
    generation: u64,
    active: bool,
    surface_epoch: u64,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::default());
}

fn notify(host: &Host) {
    if let Some(proxy) = &host.proxy {
        let _ = proxy.send_event(AcaciaEvent::IosSceneChanged);
    }
}

fn matches_scene(host: &Host, scene: &UIScene) -> bool {
    host.scene
        .as_ref()
        .is_some_and(|current| std::ptr::eq::<UIScene>(&***current, scene))
}

fn set_active(scene: &UIScene, active: bool) {
    HOST.with_borrow_mut(|host| {
        if matches_scene(host, scene) && host.active != active {
            host.active = active;
            if !active {
                host.surface_epoch = host
                    .surface_epoch
                    .checked_add(1)
                    .expect("surface epoch exhausted");
            }
            notify(host);
        }
    });
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does not
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AcaciaSceneDelegate"]
    struct AcaciaSceneDelegate;

    // SAFETY: the class subclasses NSObject, which already conforms to
    // NSObjectProtocol, and overrides none of the protocol's methods.
    unsafe impl NSObjectProtocol for AcaciaSceneDelegate {}

    // SAFETY: each method below takes the receiver and argument types UIKit
    // declares for its selector and returns nothing, and the class is
    // main-thread-only, the thread UIKit calls scene delegates on.
    unsafe impl UISceneDelegate for AcaciaSceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connect(
            &self,
            scene: &UIScene,
            session: &UISceneSession,
            _options: &UISceneConnectionOptions,
        ) {
            // Only the primary application role is configured by the bundler.
            // Do not acquire an external-display scene or choose an arbitrary
            // element of UIApplication.connectedScenes.
            let role = session.role();
            // SAFETY: reading the extern static UIKit exports; it holds an
            // immutable NSString that lives for the process lifetime.
            if &*role != unsafe { UIWindowSceneSessionRoleApplication } {
                return;
            }
            let Some(window_scene) = scene.downcast_ref::<UIWindowScene>() else {
                return;
            };
            HOST.with_borrow_mut(|host| {
                if host.scene.is_some() {
                    if !matches_scene(host, scene) {
                        tracing::error!("a second application scene is not supported");
                    }
                    return;
                }
                // UIKit owns this scene for the callback; retain it until its
                // matching disconnect notification.
                host.scene = Some(window_scene.retain());
                host.generation = host
                    .generation
                    .checked_add(1)
                    .expect("scene generation exhausted");
                host.active = false;
                notify(host);
            });
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn activated(&self, scene: &UIScene) {
            set_active(scene, true);
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn deactivated(&self, scene: &UIScene) {
            set_active(scene, false);
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn backgrounded(&self, scene: &UIScene) {
            set_active(scene, false);
        }

        #[unsafe(method(sceneDidDisconnect:))]
        fn disconnected(&self, scene: &UIScene) {
            HOST.with_borrow_mut(|host| {
                if matches_scene(host, scene) {
                    host.scene = None;
                    host.active = false;
                    notify(host);
                }
            });
        }
    }

    // SAFETY: every UIWindowSceneDelegate method is optional and the class
    // implements none, so conforming adds nothing beyond UISceneDelegate above.
    unsafe impl UIWindowSceneDelegate for AcaciaSceneDelegate {}
);

pub(in super::super) fn register(proxy: EventLoopProxy<AcaciaEvent>) {
    MainThreadMarker::new().expect("UIKit scene registration requires the main thread");
    // Register the Objective-C class before UIApplicationMain reads the plist.
    let _ = AcaciaSceneDelegate::class();
    HOST.with_borrow_mut(|host| host.proxy = Some(proxy));
}

pub(in super::super) fn snapshot() -> SceneState {
    MainThreadMarker::new().expect("UIKit scene state requires the main thread");
    HOST.with_borrow(|host| SceneState {
        connection: host.scene.as_ref().map(|_| host.generation),
        active: host.active,
        surface_epoch: host.surface_epoch,
    })
}

pub(in super::super) fn attach_window(window: &Window, make_key: bool) -> Result<(), &'static str> {
    let mtm = MainThreadMarker::new().ok_or("UIKit window attachment requires the main thread")?;
    // Clone outside the borrow: UIKit calls can synchronously invoke delegates.
    let scene = HOST
        .with_borrow(|host| host.scene.clone())
        .ok_or("no connected application scene")?;
    let native = native_window(window)?;
    // An ordinary activation retains its window association and key
    // status. Do not refocus every window while resuming its surface.
    let attachment = super::WindowAttachment::for_scene(
        native.windowScene().as_deref() == Some(&*scene),
        make_key,
    );
    if attachment == super::WindowAttachment::Unchanged {
        return Ok(());
    }
    native.setWindowScene(Some(&scene));
    native.setFrame(scene.effectiveGeometry().coordinateSpace(mtm).bounds());
    if attachment == super::WindowAttachment::KeyAndVisible {
        native.makeKeyAndVisible();
    } else {
        native.setHidden(false);
    }
    native.layoutIfNeeded();
    if native.windowScene().as_deref() != Some(&*scene) {
        return Err("UIKit did not attach the window to its application scene");
    }
    Ok(())
}

pub(in super::super) fn detach_window(window: &Window) -> Result<(), &'static str> {
    let native = native_window(window)?;
    native.setHidden(true);
    native.setWindowScene(None);
    Ok(())
}

fn native_window(window: &Window) -> Result<Retained<UIWindow>, &'static str> {
    MainThreadMarker::new().ok_or("UIKit window access requires the main thread")?;
    let handle = window
        .window_handle()
        .map_err(|_| "window has no native handle")?;
    let RawWindowHandle::UiKit(handle) = handle.as_raw() else {
        return Err("window is not UIKit");
    };
    // SAFETY: winit's public handle points to its live UIView. The Window borrow
    // keeps it alive, and all UIKit access here is confined to the main thread.
    let view = unsafe { handle.ui_view.cast::<UIView>().as_ref() };
    view.window().ok_or("view has no window")
}
