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

type RouteSlice = &'static [super::RouteSpec];

/// Cuts a core group just before the route named `api`, so a package group
/// can register between the two pieces.
fn split_before(routes: RouteSlice, api: &str) -> (RouteSlice, RouteSlice) {
    let at = routes
        .iter()
        .position(|spec| spec.api == api)
        .unwrap_or_else(|| panic!("the route group has no route {api}"));
    routes.split_at(at)
}

pub static ROUTE_GROUPS: std::sync::LazyLock<Vec<RouteSlice>> = std::sync::LazyLock::new(|| {
    // The authoring group comes in three pieces: the terrain2d package
    // group registers at 22 and the tilemap3d ones at 25 and 27, which
    // keeps every route where the schema has always listed it.
    let (authoring_head, authoring_rest) =
        split_before(authoring::ROUTES, api::AUTHORING_EDITOR_TOOLS_SET_ACTIVE);
    let (authoring_middle, authoring_tail) =
        split_before(authoring_rest, api::TILESET3D_FROM_SELECTED_MODEL);
    let mut groups = vec![
        (0, headless::ROUTES),
        (10, application::ROUTES),
        (20, authoring_head),
        (24, authoring_middle),
        (26, authoring_tail),
        (30, build::ROUTES),
        (40, packages::ROUTES),
        (50, world_document::ROUTES),
        (60, launcher::ROUTES),
        (70, assets::ROUTES),
        (80, undo::ROUTES),
        (90, world::ROUTES),
        (100, inspection::ROUTES),
        (110, diagnostics::ROUTES),
        (140, jobs::ROUTES),
        (150, live::ROUTES),
    ];
    groups.extend(
        super::PACKAGE_ROUTE_GROUPS
            .iter()
            .map(|group| (group.order, group.routes)),
    );
    groups.sort_by_key(|(order, _)| *order);
    groups.into_iter().map(|(_, routes)| routes).collect()
});
