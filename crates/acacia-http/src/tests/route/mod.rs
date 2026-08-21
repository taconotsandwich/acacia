use super::*;

fn resolve<'a>(table: &'a RouteTable, method: &Method, path: &str) -> Resolution<'a> {
    let path = CanonicalPath::parse(path).expect("canonical test path");
    table.resolve(method, &path)
}

#[test]
fn literal_routes_precede_parameter_routes() {
    let mut table = RouteTable::default();
    let parameter = table
        .register(
            Method::GET,
            "/players/{id}".to_owned(),
            ExecutionKind::Service,
        )
        .unwrap();
    let literal = table
        .register(
            Method::GET,
            "/players/current".to_owned(),
            ExecutionKind::Service,
        )
        .unwrap();

    match resolve(&table, &Method::GET, "/players/current") {
        Resolution::Match(route, params) => {
            assert_eq!(route.id, literal);
            assert!(params.is_empty());
            assert_ne!(route.id, parameter);
        }
        _ => panic!("route did not match"),
    }
}

#[test]
fn rejects_ambiguous_parameter_shapes() {
    let mut table = RouteTable::default();
    table
        .register(
            Method::GET,
            "/players/{id}".to_owned(),
            ExecutionKind::Service,
        )
        .unwrap();
    assert!(matches!(
        table.register(
            Method::GET,
            "/players/{name}".to_owned(),
            ExecutionKind::World,
        ),
        Err(HttpError::DuplicateRoute)
    ));
}

#[test]
fn exact_registration_is_idempotent_for_restart_wiring() {
    let mut table = RouteTable::default();
    let first = table
        .register(
            Method::POST,
            "/sessions/{id}".to_owned(),
            ExecutionKind::World,
        )
        .unwrap();
    let second = table
        .register(
            Method::POST,
            "/sessions/{id}".to_owned(),
            ExecutionKind::World,
        )
        .unwrap();
    assert_eq!(first, second);
    assert_eq!(table.routes.len(), 1);
}

#[test]
fn catch_all_captures_the_remaining_path() {
    let mut table = RouteTable::default();
    table
        .register(
            Method::GET,
            "/assets/{*path}".to_owned(),
            ExecutionKind::Service,
        )
        .unwrap();
    match resolve(&table, &Method::GET, "/assets/maps/arena.json") {
        Resolution::Match(_, params) => {
            assert_eq!(params[0].value, "maps/arena.json");
        }
        _ => panic!("route did not match"),
    }
}

#[test]
fn unicode_literals_and_parameters_use_strict_percent_decoding() {
    let mut table = RouteTable::default();
    table
        .register(
            Method::GET,
            "/café/{name}".to_owned(),
            ExecutionKind::Service,
        )
        .unwrap();
    match resolve(&table, &Method::GET, "/caf%C3%A9/Jos%c3%a9") {
        Resolution::Match(_, params) => assert_eq!(params[0].value, "José"),
        _ => panic!("percent-encoded Unicode route did not match"),
    }
    assert!(CanonicalPath::parse("/caf%C3%A9/%ZZ").is_err());
    assert!(matches!(
        table.register(Method::GET, "/bad/%ZZ".to_owned(), ExecutionKind::Service),
        Err(HttpError::InvalidRoute(_))
    ));
}

#[test]
fn repeated_or_trailing_slashes_never_alias_a_canonical_route() {
    let mut table = RouteTable::default();
    table
        .register(Method::GET, "/admin".to_owned(), ExecutionKind::Service)
        .unwrap();

    assert!(CanonicalPath::parse("//admin").is_err());
    assert!(CanonicalPath::parse("/admin/").is_err());
    assert!(matches!(
        table.register(Method::GET, "//admin".to_owned(), ExecutionKind::Service),
        Err(HttpError::InvalidRoute(_))
    ));
}

#[test]
fn operational_routes_are_reserved_after_canonical_decoding() {
    let mut table = RouteTable::default();
    for template in ["/%68ealth/live", "/health/%72eady", "/%6detrics"] {
        assert!(matches!(
            table.register(Method::GET, template.to_owned(), ExecutionKind::Service),
            Err(HttpError::ReservedRoute)
        ));
    }

    assert_eq!(
        CanonicalPath::parse("/%68ealth/live")
            .unwrap()
            .operational_route(),
        Some(OperationalRoute::Live)
    );
    assert_eq!(
        CanonicalPath::parse("/health/%72eady")
            .unwrap()
            .operational_route(),
        Some(OperationalRoute::Ready)
    );
    assert_eq!(
        CanonicalPath::parse("/%6detrics")
            .unwrap()
            .operational_route(),
        Some(OperationalRoute::Metrics)
    );
    assert!(CanonicalPath::parse("/health%2Flive").is_err());
}
