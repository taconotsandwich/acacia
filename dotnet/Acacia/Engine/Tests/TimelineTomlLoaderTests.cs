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

    // ---------------------------------------------------------------------
    // Minimal asset
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MinimalAsset_DurationOnly_BuildsEmptyTimeline()
    {
        var asset = TimelineTomlLoader.Load(Tbl(("duration", 5.0)));
        Assert.Equal(5f, asset.Duration);
        Assert.Empty(asset.Tracks);
        Assert.Empty(asset.Signals);
        Assert.Empty(asset.Groups);
    }

    [Fact]
    public void Load_MissingDuration_Throws()
    {
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Tbl(("tracks", new List<object>()))));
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
            ("start", 0.0),
            ("duration", 1.0),
            ("interpolation", "Linear"),
            ("keyframes", keyframes));
        var track = Tbl(
            ("name", "CameraPosition"),
            ("type", "TransformPosition"),
            ("target", "."),
            ("clips", new List<object> { clip }));

        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 1.0),
            ("tracks", new List<object> { track })));

        Assert.Single(asset.Tracks);
        Assert.Equal("CameraPosition", asset.Tracks[0].Name);
        Assert.Equal(".", asset.Tracks[0].TargetPath);
        Assert.False(asset.Tracks[0].TypeId.IsUnbound);

        var built = Assert.IsType<TimelineCurveClip<Vector3>>(asset.Tracks[0].Clips[0]);
        Assert.Equal(0f, built.StartTime);
        Assert.Equal(1f, built.Duration);
        Assert.Equal(2, built.Curve.Keyframes.Count);
        Assert.Equal(new Vector3(1f, 2f, 3f), built.Curve.Keyframes[1].Value);
    }

    // ---------------------------------------------------------------------
    // Activation track
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_ActivationTrack_ReadsActiveWhenInClipFromTrackOrClip()
    {
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "EnemyToggle"),
                    ("type", "Activation"),
                    ("target", "Enemies/Boss"),
                    ("active_when_in_clip", false),
                    ("clips", new List<object>
                    {
                        Tbl(("start", 1.0), ("duration", 2.0)),
                    })),
            })));

        var clip = Assert.IsType<TimelineActivationClip>(asset.Tracks[0].Clips[0]);
        Assert.Equal("Enemies/Boss", asset.Tracks[0].TargetPath);
        Assert.False(clip.ActiveWhenInClip);
    }

    [Fact]
    public void Load_ActivationTrack_ClipActiveFlagOverridesTrackDefault()
    {
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "EnemyToggle"),
                    ("type", "Activation"),
                    ("target", "."),
                    ("active_when_in_clip", true),
                    ("clips", new List<object>
                    {
                        Tbl(("start", 1.0), ("duration", 2.0), ("active_when_in_clip", false)),
                    })),
            })));

        var clip = Assert.IsType<TimelineActivationClip>(asset.Tracks[0].Clips[0]);
        Assert.False(clip.ActiveWhenInClip);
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

        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 2.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "SpeedOverride"),
                    ("type", "AnimationOverride"),
                    ("target", "."),
                    ("parameter_name", "Speed"),
                    ("clips", new List<object>
                    {
                        Tbl(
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
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 2.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "Cue"),
                    ("type", "Audio"),
                    ("target", "."),
                    ("clips", new List<object>
                    {
                        Tbl(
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
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "Explode"),
                    ("type", "MethodCall"),
                    ("target", "."),
                    ("component", "LevelEvents"),
                    ("method", "OnExplosion"),
                    ("clips", new List<object>
                    {
                        Tbl(("start", 2.5), ("duration", 0.0)),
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
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 5.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("clips", new List<object>
                    {
                        Tbl(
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
    // Signals and groups
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_SignalsAndGroups_AreReadAndSortedByTime()
    {
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 10.0),
            ("signals", new List<object>
            {
                Tbl(("time", 8.0), ("name", "End")),
                Tbl(("time", 2.0), ("name", "Start"), ("payload", "go")),
            }),
            ("groups", new List<object>
            {
                Tbl(("name", "Camera"), ("tracks", new List<object> { 0L, 1L })),
            })));

        Assert.Equal(2, asset.Signals.Count);
        Assert.Equal("Start", asset.Signals[0].Name);
        Assert.Equal("go", asset.Signals[0].Payload);
        Assert.Equal("End", asset.Signals[1].Name);

        Assert.Single(asset.Groups);
        Assert.Equal(new[] { 0, 1 }, asset.Groups[0].TrackIndices);
    }

    // ---------------------------------------------------------------------
    // Numeric normalization
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AcceptsLongIntAndDoubleNumerics()
    {
        // Different TOML deserializers normalize numbers differently; the loader must accept
        // long/int/double interchangeably for any numeric field.
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 5L),   // long
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "T"),
                    ("type", "TransformPosition"),
                    ("clips", new List<object>
                    {
                        Tbl(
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
    public void Load_UnknownTrackType_LeavesTrackTypeIdUnbound()
    {
        var asset = TimelineTomlLoader.Load(Tbl(
            ("duration", 1.0),
            ("tracks", new List<object>
            {
                Tbl(
                    ("name", "Custom"),
                    ("type", "MyCustomTrack"),
                    ("clips", new List<object> { Tbl(("start", 0.0), ("duration", 0.0)) })),
            })));

        Assert.True(asset.Tracks[0].TypeId.IsUnbound);
    }
}
