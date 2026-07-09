using System.Numerics;
using Acacia.Engine.Timeline;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the dictionary-based timeline loader. Inputs mirror the deserialized shape an
/// engine-side TOML parser would hand over (mixed long/double numerics, nested arrays-of-
/// tables for clips/keyframes). Covers the spec section 10 schema for the track types whose
/// binders are fully implemented today.
/// </summary>
public class TimelineTomlLoaderTests
{
    private const float Tol = 1e-5f;

    private static Dictionary<string, object?> Tbl(params (string Key, object? Value)[] entries)
    {
        var d = new Dictionary<string, object?>();
        foreach (var (k, v) in entries) d[k] = v;
        return d;
    }

    private static Dictionary<string, object?> Binding(
        string id = "Root",
        string kind = "Entity",
        bool required = true) =>
        Tbl(("id", id), ("kind", kind), ("required", required));

    private static Dictionary<string, object?> Timeline(params (string Key, object? Value)[] entries)
    {
        var d = Tbl(
            ("schema", TimelineAsset.V1Schema),
            ("duration", 1.0),
            ("bindings", new List<object> { Binding() }));
        foreach (var (key, value) in entries) d[key] = value;
        return d;
    }

    // ---------------------------------------------------------------------
    // Minimal asset
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MinimalAsset_BuildsEmptyTimeline()
    {
        var asset = TimelineTomlLoader.Load(Timeline(("duration", 5.0)));
        Assert.Equal(TimelineAsset.V1Schema, asset.Schema);
        Assert.Equal(5f, asset.Duration);
        Assert.Equal(new TimelineBindingId("Root"), asset.Bindings[0].Id);
        Assert.Empty(asset.Tracks);
        Assert.Empty(asset.Markers);
        Assert.Empty(asset.Groups);
    }

    [Fact]
    public void Load_MissingDuration_Throws()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Tbl(
            ("schema", TimelineAsset.V1Schema),
            ("bindings", new List<object>()))));
    }

    // ---------------------------------------------------------------------
    // Transform Position track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_TransformPositionTrack_BuildsCurveClipWithVec3Keyframes()
    {
        var keyframes = new List<object>
        {
            Tbl(("time", 0.0), ("value", new List<object> { 0.0, 0.0, 0.0 })),
            Tbl(("time", 1.0), ("value", new List<object> { 1.0, 2.0, 3.0 })),
        };
        var clip = Tbl(
            ("id", "Move"),
            ("start", 0.0),
            ("duration", 1.0),
            ("interpolation", "Linear"),
            ("keyframes", keyframes));
        var track = Tbl(
            ("id", "CameraPosition"),
            ("name", "CameraPosition"),
            ("type", "TransformPosition"),
            ("binding", "Root"),
            ("clips", new List<object> { clip }));

        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object> { track })));

        Assert.Single(asset.Tracks);
        Assert.Equal(new TimelineTrackId("CameraPosition"), asset.Tracks[0].Id);
        Assert.Equal("CameraPosition", asset.Tracks[0].Name);
        Assert.Equal(new TimelineBindingId("Root"), asset.Tracks[0].BindingId);
        Assert.False(asset.Tracks[0].TypeId.IsUnbound);

        var built = Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
        Assert.Equal(new TimelineClipId("Move"), built.Id);
        Assert.Equal(0f, built.StartTime);
        Assert.Equal(1f, built.Duration);
        Assert.Equal(2, built.Curve.Keyframes.Count);
        Assert.Equal(new Vector3(1f, 2f, 3f), built.Curve.Keyframes[1].Value);
    }

    // ---------------------------------------------------------------------
    // Activation track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_ActivationTrack_ReadsActiveWhenInClipFromClip()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "EnemyToggle"),
                    ("name", "EnemyToggle"),
                    ("type", "Activation"),
                    ("binding", "Boss"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "DisableBoss"),
                            ("start", 1.0),
                            ("duration", 2.0),
                            ("active_when_in_clip", false)),
                    })),
            }),
            ("bindings", new List<object> { Binding("Boss") })));

        var clip = Assert.IsType<TimelineActivationClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal(new TimelineBindingId("Boss"), asset.Tracks[0].BindingId);
        Assert.False(clip.ActiveWhenInClip);
    }

    [Fact]
    public void Load_ActivationTrack_WithoutActiveFlagDefaultsToTrue()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "EnemyToggle"),
                    ("name", "EnemyToggle"),
                    ("type", "Activation"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(("id", "EnableBoss"), ("start", 1.0), ("duration", 2.0)),
                    })),
            })));

        var clip = Assert.IsType<TimelineActivationClip>(asset.Tracks[0].Clips[0]);
        Assert.True(clip.ActiveWhenInClip);
    }

    // ---------------------------------------------------------------------
    // Animation override track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AnimationOverrideTrack_BuildsOverrideClipWithParameter()
    {
        var keyframes = new List<object>
        {
            Tbl(("time", 0.0), ("value", 0.0)),
            Tbl(("time", 1.0), ("value", 1.0)),
        };

        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 2.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "SpeedOverride"),
                    ("name", "SpeedOverride"),
                    ("type", "AnimationOverride"),
                    ("binding", "Root"),
                    ("parameter", "Speed"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "SpeedRamp"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("keyframes", keyframes)),
                    })),
            })));

        var clip = Assert.IsType<TimelineAnimationOverrideClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal("Speed", clip.ParameterName);
        Assert.Equal(1f, clip.Curve.Keyframes[1].Value, Tol);
    }

    // ---------------------------------------------------------------------
    // Audio track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AudioTrack_BuildsAudioClipWithSoundAndFadeOut()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 2.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "Cue"),
                    ("name", "Cue"),
                    ("type", "Audio"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "CueClip"),
                            ("start", 0.25),
                            ("duration", 1.0),
                            ("sound", "audio:cue"),
                            ("fade_out", 0.5)),
                    })),
            })));

        var clip = Assert.IsType<TimelineAudioClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal(AssetId.FromStableName("audio:cue"), clip.Sound.Id);
        Assert.Equal(0.5f, clip.FadeOutSeconds, Tol);
    }

    // ---------------------------------------------------------------------
    // Method-call track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MethodCallTrack_ReadsComponentAndMethodFromTrack()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "Explode"),
                    ("name", "Explode"),
                    ("type", "MethodCall"),
                    ("binding", "Root"),
                    ("component", "LevelEvents"),
                    ("method", "OnExplosion"),
                    ("clips", new List<object>
                    {
                        Tbl(("id", "ExplosionCall"), ("start", 2.5), ("duration", 0.0)),
                    })),
            })));

        var clip = Assert.IsType<TimelineMethodCallClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal(2.5f, clip.StartTime);
        Assert.Equal(0f, clip.Duration);
        Assert.Equal("LevelEvents", clip.ComponentTypeName);
        Assert.Equal("OnExplosion", clip.MethodName);
    }

    // ---------------------------------------------------------------------
    // Clip timing options
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_ClipBlendAndExtrapolation_AppliedToTimingMetadata()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "T"),
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "Move"),
                            ("start", 0.0),
                            ("duration", 2.0),
                            ("speed", 0.5),
                            ("blend_in", 0.25),
                            ("blend_out", 0.5),
                            ("blend_in_curve", "InOutSine"),
                            ("blend_out_curve", "OutQuad"),
                            ("pre_extrapolation", "Hold"),
                            ("post_extrapolation", "Loop"),
                            ("keyframes", new List<object>
                            {
                                Tbl(("time", 0.0), ("value", new List<object>{0.0,0.0,0.0})),
                                Tbl(("time", 2.0), ("value", new List<object>{1.0,1.0,1.0})),
                            })),
                    })),
            })));

        var clip = (TimelineCurveClip<Vector3>)asset.Tracks[0].Clips[0];
        Assert.Equal(0.5f, clip.SpeedMultiplier, Tol);
        Assert.Equal(0.25f, clip.BlendInDuration, Tol);
        Assert.Equal(0.5f, clip.BlendOutDuration, Tol);
        Assert.Equal(Ease.InOutSine, clip.BlendInCurve);
        Assert.Equal(Ease.OutQuad, clip.BlendOutCurve);
        Assert.Equal(ClipExtrapolation.Hold, clip.PreExtrapolation);
        Assert.Equal(ClipExtrapolation.Loop, clip.PostExtrapolation);
    }

    // ---------------------------------------------------------------------
    // Generalized built-in tracks
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_GeneralizedBuiltInTracks_BuildsTypedClips()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 4.0),
            ("bindings", new List<object>
            {
                Binding(),
                Binding("Actor", "Entity"),
                Binding("Intro", "TimeControl"),
                Binding("CameraA", "CameraRig"),
                Binding("CameraB", "CameraRig"),
                Binding("PlayableCue", "Asset"),
            }),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "ControlTrack"),
                    ("name", "Control"),
                    ("type", "Control"),
                    ("binding", "Root"),
                    ("locked", true),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "EnableActor"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("binding", "Actor"),
                            ("mode", "EnableEntity")),
                    })),
                Tbl(
                    ("id", "NestedTrack"),
                    ("name", "Nested"),
                    ("type", "NestedTimeline"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "IntroClip"),
                            ("start", 0.0),
                            ("duration", 2.0),
                            ("binding", "Intro")),
                    })),
                Tbl(
                    ("id", "CameraCutTrack"),
                    ("name", "Camera Cut"),
                    ("type", "CameraCut"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "CutA"),
                            ("start", 0.0),
                            ("duration", 0.0),
                            ("camera", "CameraA")),
                    })),
                Tbl(
                    ("id", "CameraBlendTrack"),
                    ("name", "Camera Blend"),
                    ("type", "CameraBlend"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "BlendAB"),
                            ("start", 1.0),
                            ("duration", 2.0),
                            ("from_camera", "CameraA"),
                            ("to_camera", "CameraB"),
                            ("blend_curve", "InOutSine")),
                    })),
                Tbl(
                    ("id", "PlayableTrack"),
                    ("name", "Playable"),
                    ("type", "Playable"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "PlayableClip"),
                            ("start", 2.0),
                            ("duration", 1.0),
                            ("binding", "PlayableCue")),
                    })),
            })));

        Assert.True(asset.Tracks[0].Locked);
        var control = Assert.IsType<TimelineControlClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal(new TimelineBindingId("Actor"), control.ControlledBindingId);
        Assert.Equal(TimelineControlMode.EnableEntity, control.Mode);

        var nested = Assert.IsType<TimelineNestedTimelineClip>(asset.Tracks[1].Clips[0]);
        Assert.Equal(new TimelineBindingId("Intro"), nested.TimelineBindingId);

        var cut = Assert.IsType<TimelineCameraCutClip>(asset.Tracks[2].Clips[0]);
        Assert.Equal(new TimelineBindingId("CameraA"), cut.CameraBindingId);

        var blend = Assert.IsType<TimelineCameraBlendClip>(asset.Tracks[3].Clips[0]);
        Assert.Equal(new TimelineBindingId("CameraA"), blend.FromCameraBindingId);
        Assert.Equal(new TimelineBindingId("CameraB"), blend.ToCameraBindingId);
        Assert.Equal(Ease.InOutSine, blend.BlendCurve);

        var playable = Assert.IsType<TimelinePlayableClip>(asset.Tracks[4].Clips[0]);
        Assert.Equal(new TimelineBindingId("PlayableCue"), playable.PlayableBindingId);
    }

    // ---------------------------------------------------------------------
    // Markers and groups
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MarkersAndGroups_AreReadAndSortedByTime()
    {
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 10.0),
            ("markers", new List<object>
            {
                Tbl(("id", "End"), ("type", "Signal"), ("time", 8.0)),
                Tbl(
                    ("id", "Start"),
                    ("type", "Signal"),
                    ("time", 2.0),
                    ("payload", Tbl(("value", "go")))),
            }),
            ("groups", new List<object>
            {
                Tbl(
                    ("id", "CameraGroup"),
                    ("name", "Camera"),
                    ("tracks", new List<object> { "CameraPosition", "CameraAim" })),
            })));

        Assert.Equal(2, asset.Markers.Count);
        Assert.Equal(new TimelineMarkerId("Start"), asset.Markers[0].Id);
        Assert.Equal(BuiltinMarkerTypeId.Signal.AsHandle(), asset.Markers[0].TypeId);
        Assert.Equal("go", asset.Markers[0].Payload["value"]);
        Assert.Equal(new TimelineMarkerId("End"), asset.Markers[1].Id);

        Assert.Single(asset.Groups);
        Assert.Equal(new TimelineGroupId("CameraGroup"), asset.Groups[0].Id);
        Assert.Equal(
            new[] { new TimelineTrackId("CameraPosition"), new TimelineTrackId("CameraAim") },
            asset.Groups[0].TrackIds);
    }

    // ---------------------------------------------------------------------
    // Numeric normalization
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AcceptsLongIntAndDoubleNumerics()
    {
        // Different TOML deserializers normalize float-like TOML numbers differently; the
        // loader accepts long/int/double/float for timeline float fields.
        var asset = TimelineTomlLoader.Load(Timeline(
            ("duration", 5L),   // long
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "T"),
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "Move"),
                            ("start", 1),         // int
                            ("duration", 2.0),    // double
                            ("interpolation", "Linear"),
                            ("keyframes", new List<object>
                            {
                                Tbl(("time", 0L), ("value", new List<object>{0L,0L,0L})),
                                Tbl(("time", 2.0), ("value", new List<object>{1L,1L,1L})),
                            })),
                    })),
            })));

        Assert.Equal(5f, asset.Duration);
        var clip = (TimelineCurveClip<Vector3>)asset.Tracks[0].Clips[0];
        Assert.Equal(1f, clip.StartTime);
        Assert.Equal(2f, clip.Duration);
    }

    [Fact]
    public void Load_RejectsNumericStrings()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(("duration", "5.0"))));
    }

    [Fact]
    public void Load_RejectsUnknownTopLevelKey()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("unexpected_top_level", true))));
    }

    [Fact]
    public void Load_RejectsNonStringGroupTrackIds()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("groups", new List<object>
            {
                Tbl(("id", "Camera"), ("name", "Camera"), ("tracks", new List<object> { 0.0 })),
            }))));
    }

    [Fact]
    public void Load_UnknownTrackType_Throws()
    {
        var ex = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "Custom"),
                    ("name", "Custom"),
                    ("type", "MyCustomTrack"),
                    ("binding", "Root"),
                    ("clips", new List<object> { Tbl(("id", "CustomClip"), ("start", 0.0), ("duration", 0.0)) })),
            }))));

        Assert.Contains("unknown track type", ex.Message);
    }

    [Fact]
    public void Load_MissingBinding_Throws()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "T"),
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("clips", new List<object> { Tbl(("id", "Move"), ("start", 0.0), ("duration", 0.0)) })),
            }))));
    }

    [Fact]
    public void Load_TransformPositionTrack_RejectsUnknownTrackKey()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "T"),
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("binding", "Root"),
                    ("unexpected_track_key", "."),
                    ("clips", new List<object> { Tbl(("id", "Move"), ("start", 0.0), ("duration", 0.0)) })),
            }))));
    }

    [Fact]
    public void Load_AnimationOverrideTrack_RejectsUnknownTrackKey()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "SpeedOverride"),
                    ("name", "SpeedOverride"),
                    ("type", "AnimationOverride"),
                    ("binding", "Root"),
                    ("unexpected_track_key", "Speed"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "SpeedRamp"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("keyframes", new List<object> { Tbl(("time", 0.0), ("value", 1.0)) })),
                    })),
            }))));
    }

    [Fact]
    public void Load_AnimationOverrideTrack_RejectsUnknownClipKey()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "SpeedOverride"),
                    ("name", "SpeedOverride"),
                    ("type", "AnimationOverride"),
                    ("binding", "Root"),
                    ("parameter", "Speed"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "SpeedRamp"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("unexpected_clip_key", "Other"),
                            ("keyframes", new List<object> { Tbl(("time", 0.0), ("value", 1.0)) })),
                    })),
            }))));
    }

    [Fact]
    public void Load_AudioTrack_RejectsUnknownClipKey()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "Cue"),
                    ("name", "Cue"),
                    ("type", "Audio"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "CueClip"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("unexpected_clip_key", "audio:cue")),
                    })),
            }))));
    }

    [Fact]
    public void Load_ActivationTrack_RejectsTrackLevelActiveWhenInClip()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "EnemyToggle"),
                    ("name", "EnemyToggle"),
                    ("type", "Activation"),
                    ("binding", "Root"),
                    ("active_when_in_clip", false),
                    ("clips", new List<object>
                    {
                        Tbl(("id", "Toggle"), ("start", 0.0), ("duration", 1.0)),
                    })),
            }))));
    }

    [Fact]
    public void Load_TransformPositionTrack_RejectsUnknownClipObjectKey()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "T"),
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "Move"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("unexpected_clip_object", Tbl(("mode", "Linear"))),
                            ("keyframes", new List<object>
                            {
                                Tbl(("time", 0.0), ("value", new List<object>{0.0,0.0,0.0})),
                            })),
                    })),
            }))));
    }

    [Fact]
    public void Load_InvalidEnumValue_Throws()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("id", "T"),
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("binding", "Root"),
                    ("clips", new List<object>
                    {
                        Tbl(
                            ("id", "Move"),
                            ("start", 0.0),
                            ("duration", 1.0),
                            ("interpolation", "linear"),
                            ("keyframes", new List<object>
                            {
                                Tbl(("time", 0.0), ("value", new List<object>{0.0,0.0,0.0})),
                            })),
                    })),
            }))));
    }
}
