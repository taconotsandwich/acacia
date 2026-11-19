use acacia_audio::{AudioCodec, AudioConversionProfile};

use super::{CHANNELS, CODEC, QUALITY, SAMPLE_RATE};
use super::{conversion_template, edited, parse_target, target_lines};

fn profile() -> AudioConversionProfile {
    toml::from_str(&conversion_template("speech")).unwrap()
}

#[test]
fn a_new_profile_decodes_and_validates() {
    let profile = profile();
    profile.validate().unwrap();
    assert_eq!(profile.name, "speech");
    assert_eq!(profile.settings.codec, AudioCodec::Opus);
    assert!(profile.targets.is_empty());
}

#[test]
fn a_target_starts_from_the_profile_and_the_profile_stays() {
    let start = edited(&profile(), None, QUALITY, "0.25").unwrap();
    let edited = edited(&start, Some("web"), CODEC, "qoa").unwrap();
    assert_eq!(edited.settings, start.settings);
    assert_eq!(edited.targets.len(), 1);
    assert_eq!(edited.targets[0].target, "web");
    assert_eq!(edited.targets[0].settings.codec, AudioCodec::Qoa);
    assert_eq!(edited.targets[0].settings.quality, 0.25);
}

#[test]
fn a_second_edit_of_a_target_changes_its_override() {
    let once = edited(&profile(), Some("web"), CODEC, "flac").unwrap();
    let twice = edited(&once, Some("web"), CHANNELS, "6").unwrap();
    assert_eq!(twice.targets.len(), 1);
    assert_eq!(twice.targets[0].settings.channels, Some(6));
    assert_eq!(twice.targets[0].settings.codec, AudioCodec::Flac);
}

#[test]
fn an_empty_field_takes_the_source_value_again() {
    let set = edited(&profile(), None, SAMPLE_RATE, "24000").unwrap();
    assert_eq!(set.settings.sample_rate, Some(24_000));
    let cleared = edited(&set, None, SAMPLE_RATE, "").unwrap();
    assert_eq!(cleared.settings.sample_rate, None);
}

#[test]
fn combinations_the_importer_cannot_encode_are_refused() {
    let start = profile();
    for (target, id, text, why) in [
        (None, CODEC, "vorbis", "vorbis has no encoder"),
        (None, CHANNELS, "3", "opus holds at most two channels"),
        (None, CHANNELS, "0", "must be between"),
        (None, SAMPLE_RATE, "44100", "opus cannot encode 44100 Hz"),
        (None, SAMPLE_RATE, "0", "must be nonzero"),
        (None, QUALITY, "2", "quality"),
        (Some("web"), CODEC, "vorbis", "vorbis has no encoder"),
        (None, CODEC, "aac", "not a codec"),
        (None, CHANNELS, "two", "not a channel count"),
        (None, SAMPLE_RATE, "fast", "not a sample rate"),
        (None, QUALITY, "good", "not a quality"),
    ] {
        let error = edited(&start, target, id, text).unwrap_err();
        assert!(error.contains(why), "{id} = {text}: {error}");
    }

    let stereo_mp3 = edited(&start, None, CODEC, "mp3").unwrap();
    let error = edited(&stereo_mp3, None, CHANNELS, "6").unwrap_err();
    assert!(error.contains("mp3 holds at most two channels"), "{error}");
    let surround = edited(
        &edited(&start, None, CODEC, "flac").unwrap(),
        None,
        CHANNELS,
        "6",
    );
    let error = edited(&surround.unwrap(), None, CODEC, "opus").unwrap_err();
    assert!(error.contains("opus holds at most two"), "{error}");
}

#[test]
fn only_a_build_target_can_be_named() {
    assert_eq!(parse_target("").unwrap(), None);
    assert_eq!(
        parse_target(" ios-sim ").unwrap().as_deref(),
        Some("ios-sim")
    );
    let error = parse_target("playstation").unwrap_err();
    assert!(
        error.contains("'playstation' is not a build target"),
        "{error}"
    );

    // The profile itself refuses the target, so import and the runtime loader
    // refuse it as the editor does.
    let text = format!(
        "{}\n[[targets]]\ntarget = \"playstation\"\n[targets.settings]\ncodec = \"Opus\"\n",
        conversion_template("speech")
    );
    let refused = toml::from_str::<AudioConversionProfile>(&text)
        .unwrap()
        .validate()
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("targets[0].target: 'playstation' is not a build target"),
        "{refused}"
    );
    assert_eq!(parse_target("steamos").unwrap().as_deref(), Some("steamos"));
}

#[test]
fn the_target_lines_show_what_each_target_encodes_with() {
    let start = edited(&profile(), None, QUALITY, "0.75").unwrap();
    let web = edited(&start, Some("web"), CODEC, "qoa").unwrap();
    let web = edited(&web, Some("web"), CHANNELS, "2").unwrap();
    let web = edited(&web, Some("web"), SAMPLE_RATE, "44100").unwrap();
    let lines = target_lines(&web);
    let lines: Vec<&str> = lines.lines().collect();
    // Every platform the importer encodes for, the Linux distributions included.
    assert_eq!(lines.len(), 10);
    assert_eq!(
        lines[0],
        "windows: Opus, source channels, source rate, quality 0.75"
    );
    assert_eq!(
        lines[2],
        "steamos: Opus, source channels, source rate, quality 0.75"
    );
    assert_eq!(
        lines[9],
        "web: Qoa, 2 channels, 44100 Hz, quality 0.75 (override)"
    );
}
