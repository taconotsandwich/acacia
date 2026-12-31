//! The screen under a UIKit window: the safe area of the view winit draws in,
//! the interface orientation of its scene, and the orientations its view
//! controller supports. UIKit lists no cutouts, so a window has none.

use acacia_window::ScreenOrientations;
use objc2::MainThreadMarker;
use objc2_ui_kit::{UIDevice, UIUserInterfaceIdiom};
use winit::platform::ios::{ValidOrientations, WindowExtIOS};
use winit::window::Window;

use super::super::ios_scene::native_view;
use super::{IosOrientationLock, ScreenBackend, ScreenReport, ios_orientation, ios_orientation_lock, ios_safe_area};

pub(in crate::event_loop) struct PlatformScreen;

impl ScreenBackend for PlatformScreen {
    fn report(&mut self, window: Option<&Window>) -> Option<ScreenReport> {
        let view = native_view(window?).ok()?;
        let insets = view.safeAreaInsets();
        let orientation = view
            .window()
            .and_then(|window| window.windowScene())
            .and_then(|scene| ios_orientation(scene.effectiveGeometry().interfaceOrientation().0));
        Some(ScreenReport {
            safe_area: ios_safe_area(
                insets.top,
                insets.left,
                insets.bottom,
                insets.right,
                view.contentScaleFactor(),
            ),
            cutouts: Vec::new(),
            orientation,
        })
    }

    fn hold(&mut self, window: Option<&Window>, allowed: ScreenOrientations) -> Option<ScreenOrientations> {
        let window = window?;
        let mtm = MainThreadMarker::new()?;
        let pad = UIDevice::currentDevice(mtm).userInterfaceIdiom() == UIUserInterfaceIdiom::Pad;
        let (lock, applied) = ios_orientation_lock(allowed, pad);
        window.set_valid_orientations(match lock {
            IosOrientationLock::LandscapeAndPortrait => ValidOrientations::LandscapeAndPortrait,
            IosOrientationLock::Landscape => ValidOrientations::Landscape,
            IosOrientationLock::Portrait => ValidOrientations::Portrait,
        });
        Some(applied)
    }
}
