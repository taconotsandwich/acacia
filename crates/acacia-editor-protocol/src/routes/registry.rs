#[macro_export]
macro_rules! route_group {
    (
        pub enum $route:ident;
        pub static $routes:ident;
        $(
            $constant:ident => $variant:ident {
                api: $api:literal,
                kind: $kind:ident,
                binding: $binding:expr,
                description: $description:literal,
                arguments: [
                    $(($argument:literal, $ty:literal, $required:literal, $argument_description:literal)),* $(,)?
                ],
                result: $result:literal,
                requirements: [$($requirement:expr),* $(,)?],
                refresh: [$($refresh:expr),* $(,)?],
                notes: [$($note:expr),* $(,)?],
            }
        )*
    ) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $route {
            $($variant),*
        }

        impl $route {
            pub fn from_operation(operation: &str) -> Option<Self> {
                match operation {
                    $(stringify!($variant) => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }

        pub mod api {
            $(pub const $constant: &str = $api;)*
        }

        pub static $routes: &[$crate::routes::RouteSpec] = &[
            $(
                $crate::routes::RouteSpec {
                    constant: stringify!($constant),
                    api: api::$constant,
                    kind: $crate::routes::RouteKind::$kind,
                    requirements: &[$($requirement),*],
                    description: $description,
                    arguments: &[
                        $(
                            $crate::routes::RouteArgument {
                                name: $argument,
                                ty: $ty,
                                required: $required,
                                description: $argument_description,
                            },
                        )*
                    ],
                    result: $result,
                    refresh: &[$($refresh),*],
                    notes: &[$($note),*],
                    binding: $binding,
                },
            )*
        ];
    };
}

mod application;
mod assets;
mod authoring;
mod build;
mod diagnostics;
mod headless;
mod inspection;
mod jobs;
mod launcher;
mod live;
mod managed;
mod packages;
mod undo;
mod world;
mod world_document;

pub use application::ApplicationRoute;
pub use assets::AssetsRoute;
pub use authoring::AuthoringRoute;
pub use build::BuildRoute;
pub use diagnostics::DiagnosticsRoute;
pub use headless::HeadlessRoute;
pub use inspection::InspectionRoute;
pub use jobs::JobsRoute;
pub use launcher::LauncherRoute;
pub use packages::PackagesRoute;
pub use undo::UndoRoute;
pub use world::WorldRoute;
pub use world_document::WorldDocumentRoute;

pub(super) const fn managed_route_ids() -> &'static [super::RouteId] {
    managed::ROUTE_IDS
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostRoute {
    Headless(HeadlessRoute),
    Application(ApplicationRoute),
    Authoring(AuthoringRoute),
    Build(BuildRoute),
    Packages(PackagesRoute),
    WorldDocument(WorldDocumentRoute),
    Launcher(LauncherRoute),
    Assets(AssetsRoute),
    Undo(UndoRoute),
    World(WorldRoute),
    Inspection(InspectionRoute),
    Diagnostics(DiagnosticsRoute),
    Jobs(JobsRoute),
    Package(super::PackageRoute),
}

pub mod api {
    pub use super::application::api::*;
    pub use super::assets::api::*;
    pub use super::authoring::api::*;
    pub use super::build::api::*;
    pub use super::diagnostics::api::*;
    pub use super::headless::api::*;
    pub use super::inspection::api::*;
    pub use super::jobs::api::*;
    pub use super::launcher::api::*;
    pub use super::live::api::*;
    pub use super::managed::api::*;
    pub use super::packages::api::*;
    pub use super::undo::api::*;
    pub use super::world::api::*;
    pub use super::world_document::api::*;
}

pub static ROUTE_GROUPS: std::sync::LazyLock<Vec<&'static [super::RouteSpec]>> =
    std::sync::LazyLock::new(|| {
        let mut groups = vec![
            (0, headless::ROUTES),
            (1, application::ROUTES),
            (2, authoring::ROUTES),
            (3, build::ROUTES),
            (4, packages::ROUTES),
            (5, world_document::ROUTES),
            (6, launcher::ROUTES),
            (7, assets::ROUTES),
            (8, undo::ROUTES),
            (9, world::ROUTES),
            (10, inspection::ROUTES),
            (11, diagnostics::ROUTES),
            (14, jobs::ROUTES),
            (15, live::ROUTES),
        ];
        groups.extend(
            super::PACKAGE_ROUTE_GROUPS
                .iter()
                .map(|group| (group.order, group.routes)),
        );
        groups.sort_by_key(|(order, _)| *order);
        groups.into_iter().map(|(_, routes)| routes).collect()
    });
