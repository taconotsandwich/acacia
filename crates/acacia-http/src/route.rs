use std::collections::HashSet;

use http::Method;

use crate::HttpError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OperationalRoute {
    Live,
    Ready,
    Metrics,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CanonicalPath {
    segments: Vec<String>,
}

impl CanonicalPath {
    pub(crate) fn parse(path: &str) -> Result<Self, ()> {
        if !path.starts_with('/') {
            return Err(());
        }
        let raw_segments = split_path(path);
        if raw_segments.iter().any(|segment| segment.is_empty()) {
            return Err(());
        }
        let segments = raw_segments
            .into_iter()
            .map(|segment| decode_segment(segment).map_err(|_| ()))
            .collect::<Result<_, _>>()?;
        Ok(Self { segments })
    }

    pub(crate) fn operational_route(&self) -> Option<OperationalRoute> {
        match self.segments.as_slice() {
            [health, live] if health == "health" && live == "live" => Some(OperationalRoute::Live),
            [health, ready] if health == "health" && ready == "ready" => {
                Some(OperationalRoute::Ready)
            }
            [metrics] if metrics == "metrics" => Some(OperationalRoute::Metrics),
            _ => None,
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RouteId(pub u64);

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExecutionKind {
    Service = 0,
    World = 1,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteParam {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug)]
enum Segment {
    Literal(String),
    Param(String),
    CatchAll(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Route {
    pub id: RouteId,
    pub method: Method,
    pub template: String,
    pub execution: ExecutionKind,
    segments: Vec<Segment>,
    shape: String,
    specificity: usize,
}

impl Route {
    fn parse(
        id: RouteId,
        method: Method,
        template: String,
        execution: ExecutionKind,
    ) -> Result<Self, HttpError> {
        if !template.starts_with('/') {
            return Err(HttpError::InvalidRoute(
                "route template must start with '/'".to_owned(),
            ));
        }
        if template.len() > 8 * 1024 {
            return Err(HttpError::InvalidRoute(
                "route template exceeds 8192 bytes".to_owned(),
            ));
        }
        if template.contains('?') || template.contains('#') {
            return Err(HttpError::InvalidRoute(
                "route template cannot contain a query or fragment".to_owned(),
            ));
        }
        let raw_segments = split_path(&template);
        let mut names = HashSet::new();
        let mut segments = Vec::with_capacity(raw_segments.len());
        let mut shape = String::new();
        let mut specificity = 0usize;

        for (index, raw) in raw_segments.iter().enumerate() {
            shape.push('/');
            if raw.starts_with('{') || raw.ends_with('}') {
                if !(raw.starts_with('{') && raw.ends_with('}')) {
                    return Err(HttpError::InvalidRoute(format!(
                        "route segment '{raw}' has unmatched braces"
                    )));
                }
                let inner = &raw[1..raw.len() - 1];
                let (catch_all, name) = match inner.strip_prefix('*') {
                    Some(name) => (true, name),
                    None => (false, inner),
                };
                validate_param_name(name)?;
                if !names.insert(name.to_owned()) {
                    return Err(HttpError::InvalidRoute(format!(
                        "duplicate route parameter '{name}'"
                    )));
                }
                if catch_all {
                    if index + 1 != raw_segments.len() {
                        return Err(HttpError::InvalidRoute(
                            "catch-all parameter must be the final segment".to_owned(),
                        ));
                    }
                    shape.push('*');
                    segments.push(Segment::CatchAll(name.to_owned()));
                } else {
                    shape.push(':');
                    specificity += 1;
                    segments.push(Segment::Param(name.to_owned()));
                }
            } else {
                if raw.is_empty() {
                    return Err(HttpError::InvalidRoute(
                        "route template cannot contain empty segments".to_owned(),
                    ));
                }
                if raw.contains('{') || raw.contains('}') {
                    return Err(HttpError::InvalidRoute(format!(
                        "route segment '{raw}' must use a whole-segment parameter"
                    )));
                }
                let literal = decode_segment(raw).map_err(|message| {
                    HttpError::InvalidRoute(format!("route segment '{raw}' {message}"))
                })?;
                shape.push_str(&literal);
                specificity += 1_000;
                segments.push(Segment::Literal(literal));
            }
        }

        if template == "/" {
            shape.push('/');
            specificity = usize::MAX;
        }
        if route_operational_route(&segments).is_some() {
            return Err(HttpError::ReservedRoute);
        }

        Ok(Self {
            id,
            method,
            template,
            execution,
            segments,
            shape,
            specificity,
        })
    }

    fn capture(&self, parts: &[String]) -> Option<Vec<RouteParam>> {
        let has_catch_all = matches!(self.segments.last(), Some(Segment::CatchAll(_)));
        if (!has_catch_all && parts.len() != self.segments.len())
            || (has_catch_all && parts.len() + 1 < self.segments.len())
        {
            return None;
        }

        let mut params = Vec::new();
        for (index, segment) in self.segments.iter().enumerate() {
            match segment {
                Segment::Literal(expected) if parts.get(index) != Some(expected) => {
                    return None;
                }
                Segment::Literal(_) => {}
                Segment::Param(name) => params.push(RouteParam {
                    name: name.clone(),
                    value: parts.get(index)?.clone(),
                }),
                Segment::CatchAll(name) => {
                    params.push(RouteParam {
                        name: name.clone(),
                        value: parts[index..].join("/"),
                    });
                    break;
                }
            }
        }
        Some(params)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RouteTable {
    routes: Vec<Route>,
    next_id: u64,
}

pub(crate) enum Resolution<'a> {
    Match(&'a Route, Vec<RouteParam>),
    MethodNotAllowed(Vec<Method>),
    NotFound,
}

impl RouteTable {
    pub fn register(
        &mut self,
        method: Method,
        template: String,
        execution: ExecutionKind,
    ) -> Result<RouteId, HttpError> {
        if let Some(existing) = self.routes.iter().find(|existing| {
            existing.method == method
                && existing.template == template
                && existing.execution == execution
        }) {
            return Ok(existing.id);
        }
        self.next_id = self.next_id.checked_add(1).ok_or_else(|| {
            HttpError::InvalidRoute("route identifier space exhausted".to_owned())
        })?;
        let route = Route::parse(RouteId(self.next_id), method, template, execution)?;
        if self
            .routes
            .iter()
            .any(|existing| existing.method == route.method && existing.shape == route.shape)
        {
            return Err(HttpError::DuplicateRoute);
        }
        let id = route.id;
        self.routes.push(route);
        self.routes.sort_by(|left, right| {
            right
                .specificity
                .cmp(&left.specificity)
                .then_with(|| left.id.0.cmp(&right.id.0))
        });
        Ok(id)
    }

    pub fn resolve<'a>(&'a self, method: &Method, path: &CanonicalPath) -> Resolution<'a> {
        let mut allowed = Vec::new();
        for route in &self.routes {
            let Some(params) = route.capture(&path.segments) else {
                continue;
            };
            if route.method == *method {
                return Resolution::Match(route, params);
            }
            if !allowed.contains(&route.method) {
                allowed.push(route.method.clone());
            }
        }
        if allowed.is_empty() {
            Resolution::NotFound
        } else {
            allowed.sort_by(|left, right| left.as_str().cmp(right.as_str()));
            Resolution::MethodNotAllowed(allowed)
        }
    }
}

fn split_path(path: &str) -> Vec<&str> {
    if path == "/" {
        Vec::new()
    } else {
        path.strip_prefix('/').unwrap_or(path).split('/').collect()
    }
}

fn decode_segment(segment: &str) -> Result<String, &'static str> {
    let input = segment.as_bytes();
    let mut output = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] != b'%' {
            output.push(input[index]);
            index += 1;
            continue;
        }
        let high = *input
            .get(index + 1)
            .ok_or("has a truncated percent escape")?;
        let low = *input
            .get(index + 2)
            .ok_or("has a truncated percent escape")?;
        let decoded = hex(high)
            .and_then(|high| hex(low).map(|low| (high << 4) | low))
            .ok_or("has an invalid percent escape")?;
        if decoded == b'/' {
            return Err("cannot contain an encoded path separator");
        }
        output.push(decoded);
        index += 3;
    }
    String::from_utf8(output).map_err(|_| "does not decode to valid UTF-8")
}

fn route_operational_route(segments: &[Segment]) -> Option<OperationalRoute> {
    match segments {
        [Segment::Literal(health), Segment::Literal(live)]
            if health == "health" && live == "live" =>
        {
            Some(OperationalRoute::Live)
        }
        [Segment::Literal(health), Segment::Literal(ready)]
            if health == "health" && ready == "ready" =>
        {
            Some(OperationalRoute::Ready)
        }
        [Segment::Literal(metrics)] if metrics == "metrics" => Some(OperationalRoute::Metrics),
        _ => None,
    }
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn validate_param_name(name: &str) -> Result<(), HttpError> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(HttpError::InvalidRoute(
            "route parameter name cannot be empty".to_owned(),
        ));
    };
    if !(first == '_' || first.is_ascii_alphabetic())
        || !chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
    {
        return Err(HttpError::InvalidRoute(format!(
            "route parameter '{name}' is not an ASCII identifier"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
