use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedStreamRoute {
    Source,
    Release,
}
test_access! {

pub(super) fn capture(voice: &ActiveVoice) -> Option<[Option<RecordedStreamRoute>; 2]> {
    let mut routes = [None, None];
    for (slot, route) in routes.iter_mut().zip(&voice.time_stretch_routes) {
        let Some(route) = route else {
            continue;
        };
        *slot = Some(
            if matches!(&voice.sample_source, VoiceSampleSource::Stream(stream) if route.matches(stream))
            {
                RecordedStreamRoute::Source
            } else if voice
                .release_source
                .as_ref()
                .is_some_and(|stream| route.matches(stream))
            {
                RecordedStreamRoute::Release
            } else {
                return None;
            },
        );
    }
    Some(routes)
}
}
test_access! {

pub(super) fn validate(
    routes: [Option<RecordedStreamRoute>; 2],
    source: &super::super::RecordedSource,
) -> Result<(), AudioError> {
    if routes[0].is_some() && routes[0] == routes[1] {
        return Err(super::super::replay::invalid(
            "duplicate time-stretch stream route",
        ));
    }
    for route in routes.into_iter().flatten() {
        let valid = match (source, route) {
            (super::super::RecordedSource::Stream { .. }, RecordedStreamRoute::Source) => true,
            (
                super::super::RecordedSource::Stream { release, .. },
                RecordedStreamRoute::Release,
            ) => release.is_some(),
            _ => false,
        };
        if !valid {
            return Err(super::super::replay::invalid(
                "time-stretch route requires its recorded stream",
            ));
        }
    }
    Ok(())
}
}

pub(super) fn restore(routes: [Option<RecordedStreamRoute>; 2], voice: &mut ActiveVoice) {
    voice.time_stretch_routes = routes.map(|route| {
        route.map(|route| match route {
            RecordedStreamRoute::Source => {
                let VoiceSampleSource::Stream(stream) = &voice.sample_source else {
                    unreachable!("validated source route");
                };
                stream.playback_route()
            }
            RecordedStreamRoute::Release => voice
                .release_source
                .as_ref()
                .expect("validated release route")
                .playback_route(),
        })
    });
}
