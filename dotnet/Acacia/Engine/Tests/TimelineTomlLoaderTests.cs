using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Input;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the dictionary-based timeline loader. Inputs mirror the deserialized shape an
/// engine-side TOML parser would hand over (mixed long/double numerics, nested arrays-of-
/// tables for clips/keyframes). Covers the inline TOML schema for the track types whose
/// binders are fully implemented today.
/// </summary>
public partial class TimelineTomlLoaderTests
{
    private const float Tol = 1e-5f;

    private static Dictionary<string, object?> Tbl(params (string Key, object? Value)[] entries)
    {
        var d = new Dictionary<string, object?>();
        foreach (var (k, v) in entries)
            d[k] = v;
        return d;
    }

    private static Dictionary<string, object?> Binding(
        string id = "Root",
        string kind = "Entity",
        bool required = true
    ) => Tbl(("id", id), ("kind", kind), ("required", required));

    private static Dictionary<string, object?> Timeline(params (string Key, object? Value)[] entries)
    {
        var d = Tbl(
            ("schema", TimelineDefinition.SchemaId),
            ("duration", 1.0),
            ("bindings", new List<object> { Binding() })
        );
        foreach (var (key, value) in entries)
            d[key] = value;
        return d;
    }

    // ---------------------------------------------------------------------
    // Minimal asset
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MinimalAsset_BuildsEmptyTimeline()
    {
        var asset = TimelineTomlLoader.Load(Timeline(("duration", 5.0)));
        Assert.Equal(TimelineDefinition.SchemaId, asset.Schema);
        Assert.Equal(5f, asset.Duration);
        Assert.Equal(new TimelineBindingId("Root"), asset.Bindings[0].Id);
        Assert.Empty(asset.Tracks);
        Assert.Empty(asset.Markers);
        Assert.Empty(asset.Groups);
    }

    [Fact]
    public void Load_MissingDuration_Throws()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(Tbl(("schema", TimelineDefinition.SchemaId), ("bindings", new List<object>())))
        );
    }

    // ---------------------------------------------------------------------
    // Transform Position track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_Transform3DPositionTrack_BuildsCurveClipWithVec3Keyframes()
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
            ("keyframes", keyframes)
        );
        var track = Tbl(
            ("id", "CameraPosition"),
            ("name", "CameraPosition"),
            ("type", "Transform3DPosition"),
            ("binding", "Root"),
            ("clips", new List<object> { clip })
        );

        var asset = TimelineTomlLoader.Load(Timeline(("duration", 1.0), ("tracks", new List<object> { track })));

        Assert.Single(asset.Tracks);
        Assert.Equal(new TimelineTrackId("CameraPosition"), asset.Tracks[0].Id);
        Assert.Equal("CameraPosition", asset.Tracks[0].Name);
        Assert.Equal(new TimelineBindingId("Root"), asset.Tracks[0].BindingId);
        Assert.False(asset.Tracks[0].TypeId.IsUnbound);

        var built = Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
        Assert.Equal(new TimelineClipId("Move"), built.Id);
        Assert.Equal(0f, built.StartTime);
        Assert.Equal(1f, built.Duration);
        Assert.Equal(2, built.Curve.Keys.Count);
        Assert.Equal(new Vector3(1f, 2f, 3f), built.Curve.Keys[1].Value);
    }

    // ---------------------------------------------------------------------
    // Activation track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_ActivationTrack_ReadsActiveWhenInClipFromClip()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 5.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "EnemyToggle"),
                            ("name", "EnemyToggle"),
                            ("type", "Activation"),
                            ("binding", "Boss"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(
                                        ("id", "DisableBoss"),
                                        ("start", 1.0),
                                        ("duration", 2.0),
                                        ("active_when_in_clip", false)
                                    ),
                                }
                            )
                        ),
                    }
                ),
                ("bindings", new List<object> { Binding("Boss") })
            )
        );

        var clip = Assert.IsType<TimelineActivationClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal(new TimelineBindingId("Boss"), asset.Tracks[0].BindingId);
        Assert.False(clip.ActiveWhenInClip);
    }

    [Fact]
    public void Load_ActivationTrack_WithoutActiveFlagDefaultsToTrue()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 5.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "EnemyToggle"),
                            ("name", "EnemyToggle"),
                            ("type", "Activation"),
                            ("binding", "Root"),
                            ("clips", new List<object> { Tbl(("id", "EnableBoss"), ("start", 1.0), ("duration", 2.0)) })
                        ),
                    }
                )
            )
        );

        var clip = Assert.IsType<TimelineActivationClip>(asset.Tracks[0].Clips[0]);
        Assert.True(clip.ActiveWhenInClip);
    }

    // ---------------------------------------------------------------------
    // Animation override track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AnimationOverrideTrack_BuildsOverrideClipWithParameter()
    {
        var keyframes = new List<object> { Tbl(("time", 0.0), ("value", 0.0)), Tbl(("time", 1.0), ("value", 1.0)) };

        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 2.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "SpeedOverride"),
                            ("name", "SpeedOverride"),
                            ("type", "AnimationOverride"),
                            ("binding", "Root"),
                            ("parameter", "Speed"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(
                                        ("id", "SpeedRamp"),
                                        ("start", 0.0),
                                        ("duration", 1.0),
                                        ("keyframes", keyframes)
                                    ),
                                }
                            )
                        ),
                    }
                )
            )
        );

        var clip = Assert.IsType<TimelineAnimationOverrideClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal("Speed", clip.ParameterName);
        Assert.Equal(1f, clip.Curve.Keys[1].Value, Tol);
    }

    // ---------------------------------------------------------------------
    // Audio track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AudioTrack_BuildsAudioClipWithSoundAndFadeOut()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 2.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "Cue"),
                            ("name", "Cue"),
                            ("type", "Audio"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(
                                        ("id", "CueClip"),
                                        ("start", 0.25),
                                        ("duration", 1.0),
                                        ("sound", "3f2a8c1e-5b7d-4e9a-a1c2-6d8e0f4b7a95"),
                                        ("fade_out", 0.5)
                                    ),
                                }
                            )
                        ),
                    }
                )
            )
        );

        var clip = Assert.IsType<TimelineAudioClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal(AssetId.Parse("3f2a8c1e-5b7d-4e9a-a1c2-6d8e0f4b7a95"), clip.Sound.Id);
        Assert.Equal(0.5f, clip.FadeOutSeconds, Tol);
    }

    [Theory]
    [InlineData("audio:cue")]
    [InlineData(" ")]
    [InlineData("00000000-0000-0000-0000-000000000000")]
    public void Load_AudioTrack_RejectsASoundThatIsNotAnAssetId(string sound)
    {
        var error = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 2.0),
                    (
                        "tracks",
                        new List<object>
                        {
                            Tbl(
                                ("id", "Cue"),
                                ("name", "Cue"),
                                ("type", "Audio"),
                                ("binding", "Root"),
                                (
                                    "clips",
                                    new List<object>
                                    {
                                        Tbl(("id", "CueClip"), ("start", 0.0), ("duration", 1.0), ("sound", sound)),
                                    }
                                )
                            ),
                        }
                    )
                )
            )
        );

        Assert.Contains($"invalid sound asset id '{sound}'", error.Message);
    }

    [Fact]
    public void Load_AudioTrack_EmptySoundIsTheEmptyRef()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 2.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "Cue"),
                            ("name", "Cue"),
                            ("type", "Audio"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(("id", "CueClip"), ("start", 0.0), ("duration", 1.0), ("sound", "")),
                                }
                            )
                        ),
                    }
                )
            )
        );

        Assert.True(Assert.IsType<TimelineAudioClip>(asset.Tracks[0].Clips[0]).Sound.IsEmpty);
    }

    // ---------------------------------------------------------------------
    // Method-call track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MethodCallTrack_ReadsComponentAndMethodFromTrack()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 5.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "Explode"),
                            ("name", "Explode"),
                            ("type", "MethodCall"),
                            ("binding", "Root"),
                            ("component", "LevelEvents"),
                            ("method", "OnExplosion"),
                            (
                                "clips",
                                new List<object> { Tbl(("id", "ExplosionCall"), ("start", 2.5), ("duration", 0.0)) }
                            )
                        ),
                    }
                )
            )
        );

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
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 5.0),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "T"),
                            ("name", "T"),
                            ("type", "Transform3DPosition"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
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
                                        ("pre_extrapolation", "Clamp"),
                                        ("post_extrapolation", "Loop"),
                                        (
                                            "keyframes",
                                            new List<object>
                                            {
                                                Tbl(("time", 0.0), ("value", new List<object> { 0.0, 0.0, 0.0 })),
                                                Tbl(("time", 2.0), ("value", new List<object> { 1.0, 1.0, 1.0 })),
                                            }
                                        )
                                    ),
                                }
                            )
                        ),
                    }
                )
            )
        );

        var clip = (TimelineCurveClip<Vector3>)asset.Tracks[0].Clips[0];
        Assert.Equal(0.5f, clip.SpeedMultiplier, Tol);
        Assert.Equal(0.25f, clip.BlendInDuration, Tol);
        Assert.Equal(0.5f, clip.BlendOutDuration, Tol);
        Assert.Equal(Ease.InOutSine, clip.BlendInCurve);
        Assert.Equal(Ease.OutQuad, clip.BlendOutCurve);
        Assert.Equal(CurveExtrapolation.Clamp, clip.PreExtrapolation);
        Assert.Equal(CurveExtrapolation.Loop, clip.PostExtrapolation);
    }

    // ---------------------------------------------------------------------
    // Generalized built-in tracks
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_GeneralizedBuiltInTracks_BuildsTypedClips()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 4.0),
                (
                    "bindings",
                    new List<object>
                    {
                        Binding(),
                        Binding("Actor", "Entity"),
                        Binding("Intro", "TimeControl"),
                        Binding("CameraA", "CameraRig"),
                        Binding("CameraB", "CameraRig"),
                        Binding("PlayableCue", "Asset"),
                    }
                ),
                (
                    "tracks",
                    new List<object>
                    {
                        Tbl(
                            ("id", "ControlTrack"),
                            ("name", "Control"),
                            ("type", "Control"),
                            ("binding", "Root"),
                            ("locked", true),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(
                                        ("id", "EnableActor"),
                                        ("start", 0.0),
                                        ("duration", 1.0),
                                        ("binding", "Actor"),
                                        ("mode", "EnableEntity")
                                    ),
                                }
                            )
                        ),
                        Tbl(
                            ("id", "NestedTrack"),
                            ("name", "Nested"),
                            ("type", "NestedTimeline"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(("id", "IntroClip"), ("start", 0.0), ("duration", 2.0), ("binding", "Intro")),
                                }
                            )
                        ),
                        Tbl(
                            ("id", "CameraCutTrack"),
                            ("name", "Camera Cut"),
                            ("type", "CameraCut"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(("id", "CutA"), ("start", 0.0), ("duration", 0.0), ("camera", "CameraA")),
                                }
                            )
                        ),
                        Tbl(
                            ("id", "CameraBlendTrack"),
                            ("name", "Camera Blend"),
                            ("type", "CameraBlend"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(
                                        ("id", "BlendAB"),
                                        ("start", 1.0),
                                        ("duration", 2.0),
                                        ("from_camera", "CameraA"),
                                        ("to_camera", "CameraB"),
                                        ("blend_curve", "InOutSine")
                                    ),
                                }
                            )
                        ),
                        Tbl(
                            ("id", "PlayableTrack"),
                            ("name", "Playable"),
                            ("type", "Playable"),
                            ("binding", "Root"),
                            (
                                "clips",
                                new List<object>
                                {
                                    Tbl(
                                        ("id", "PlayableClip"),
                                        ("start", 2.0),
                                        ("duration", 1.0),
                                        ("binding", "PlayableCue")
                                    ),
                                }
                            )
                        ),
                    }
                )
            )
        );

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
}
