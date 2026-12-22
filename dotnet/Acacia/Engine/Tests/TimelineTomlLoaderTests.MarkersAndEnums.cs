using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Input;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class TimelineTomlLoaderTests
{
    // ---------------------------------------------------------------------
    // Markers and groups
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_MarkersAndGroups_AreReadAndSortedByTime()
    {
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 10.0),
                (
                    "markers",
                    new List<object>
                    {
                        Tbl(("id", "End"), ("type", "Signal"), ("time", 8.0)),
                        Tbl(("id", "Start"), ("type", "Signal"), ("time", 2.0), ("payload", Tbl(("value", "go")))),
                    }
                ),
                (
                    "groups",
                    new List<object>
                    {
                        Tbl(
                            ("id", "CameraGroup"),
                            ("name", "Camera"),
                            ("tracks", new List<object> { "CameraPosition", "CameraAim" })
                        ),
                    }
                )
            )
        );

        Assert.Equal(2, asset.Markers.Count);
        Assert.Equal(new TimelineMarkerId("Start"), asset.Markers[0].Id);
        Assert.Equal(BuiltinMarkerTypeId.Signal.AsHandle(), asset.Markers[0].TypeId);
        Assert.Equal("go", asset.Markers[0].Payload["value"]);
        Assert.Equal(new TimelineMarkerId("End"), asset.Markers[1].Id);

        Assert.Single(asset.Groups);
        Assert.Equal(new TimelineGroupId("CameraGroup"), asset.Groups[0].Id);
        Assert.Equal(
            new[] { new TimelineTrackId("CameraPosition"), new TimelineTrackId("CameraAim") },
            asset.Groups[0].TrackIds
        );
    }

    // ---------------------------------------------------------------------
    // Numeric normalization
    // ---------------------------------------------------------------------

    [Fact]
    public void Load_AcceptsLongIntAndDoubleNumerics()
    {
        // Different TOML deserializers normalize float-like TOML numbers differently; the
        // loader accepts long/int/double/float for timeline float fields.
        var asset = TimelineTomlLoader.Load(
            Timeline(
                ("duration", 5L), // long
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
                                        ("start", 1), // int
                                        ("duration", 2.0), // double
                                        ("interpolation", "Linear"),
                                        (
                                            "keyframes",
                                            new List<object>
                                            {
                                                Tbl(("time", 0L), ("value", new List<object> { 0L, 0L, 0L })),
                                                Tbl(("time", 2.0), ("value", new List<object> { 1L, 1L, 1L })),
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
        Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(Timeline(("unexpected_top_level", true))));
    }

    [Fact]
    public void Load_RejectsNonStringGroupTrackIds()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    (
                        "groups",
                        new List<object>
                        {
                            Tbl(("id", "Camera"), ("name", "Camera"), ("tracks", new List<object> { 0.0 })),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_UnknownTrackType_Throws()
    {
        var ex = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    (
                        "tracks",
                        new List<object>
                        {
                            Tbl(
                                ("id", "Custom"),
                                ("name", "Custom"),
                                ("type", "MyCustomTrack"),
                                ("binding", "Root"),
                                (
                                    "clips",
                                    new List<object> { Tbl(("id", "CustomClip"), ("start", 0.0), ("duration", 0.0)) }
                                )
                            ),
                        }
                    )
                )
            )
        );

        Assert.Contains("unknown track type", ex.Message);
    }

    [Fact]
    public void Load_MissingBinding_Throws()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    (
                        "tracks",
                        new List<object>
                        {
                            Tbl(
                                ("id", "T"),
                                ("name", "T"),
                                ("type", "Transform3DPosition"),
                                ("clips", new List<object> { Tbl(("id", "Move"), ("start", 0.0), ("duration", 0.0)) })
                            ),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_Transform3DPositionTrack_RejectsUnknownTrackKey()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    (
                        "tracks",
                        new List<object>
                        {
                            Tbl(
                                ("id", "T"),
                                ("name", "T"),
                                ("type", "Transform3DPosition"),
                                ("binding", "Root"),
                                ("unexpected_track_key", "."),
                                ("clips", new List<object> { Tbl(("id", "Move"), ("start", 0.0), ("duration", 0.0)) })
                            ),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_AnimationOverrideTrack_RejectsUnknownTrackKey()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    (
                        "tracks",
                        new List<object>
                        {
                            Tbl(
                                ("id", "SpeedOverride"),
                                ("name", "SpeedOverride"),
                                ("type", "AnimationOverride"),
                                ("binding", "Root"),
                                ("unexpected_track_key", "Speed"),
                                (
                                    "clips",
                                    new List<object>
                                    {
                                        Tbl(
                                            ("id", "SpeedRamp"),
                                            ("start", 0.0),
                                            ("duration", 1.0),
                                            ("keyframes", new List<object> { Tbl(("time", 0.0), ("value", 1.0)) })
                                        ),
                                    }
                                )
                            ),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_AnimationOverrideTrack_RejectsUnknownClipKey()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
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
                                            ("unexpected_clip_key", "Other"),
                                            ("keyframes", new List<object> { Tbl(("time", 0.0), ("value", 1.0)) })
                                        ),
                                    }
                                )
                            ),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_AudioTrack_RejectsUnknownClipKey()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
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
                                            ("start", 0.0),
                                            ("duration", 1.0),
                                            ("unexpected_clip_key", "audio:cue")
                                        ),
                                    }
                                )
                            ),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_ActivationTrack_RejectsTrackLevelActiveWhenInClip()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    (
                        "tracks",
                        new List<object>
                        {
                            Tbl(
                                ("id", "EnemyToggle"),
                                ("name", "EnemyToggle"),
                                ("type", "Activation"),
                                ("binding", "Root"),
                                ("active_when_in_clip", false),
                                ("clips", new List<object> { Tbl(("id", "Toggle"), ("start", 0.0), ("duration", 1.0)) })
                            ),
                        }
                    )
                )
            )
        );
    }

    [Fact]
    public void Load_Transform3DPositionTrack_RejectsUnknownClipObjectKey()
    {
        Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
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
                                            ("duration", 1.0),
                                            ("unexpected_clip_object", Tbl(("mode", "Linear"))),
                                            (
                                                "keyframes",
                                                new List<object>
                                                {
                                                    Tbl(("time", 0.0), ("value", new List<object> { 0.0, 0.0, 0.0 })),
                                                }
                                            )
                                        ),
                                    }
                                )
                            ),
                        }
                    )
                )
            )
        );
    }

    [Theory]
    [InlineData("LINEAR")]
    [InlineData("1")]
    [InlineData(" Linear")]
    [InlineData("Step, Linear")]
    public void Load_InterpolationThatIsNotAMemberName_Throws(string interpolation)
    {
        var ex = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(MoveTimeline(("interpolation", interpolation)))
        );

        Assert.Equal($"timeline TOML: unknown interpolation mode '{interpolation}'", ex.Message);
    }

    [Theory]
    [InlineData("7")]
    [InlineData("99")]
    [InlineData(" Linear")]
    [InlineData("InSine, OutSine")]
    public void Load_EaseThatIsNotAMemberName_Throws(string ease)
    {
        var ex = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(MoveTimeline(("blend_in_curve", ease))));

        Assert.Equal($"timeline TOML: unknown ease '{ease}'", ex.Message);
    }

    [Fact]
    public void Load_EnumValuesReadAsTheSerializerReadsThem()
    {
        var asset = TimelineTomlLoader.Load(
            MoveTimeline(("interpolation", "step"), ("blend_in_curve", "in_out_sine"), ("post_extrapolation", "loop"))
        );

        var clip = (TimelineCurveClip<Vector3>)asset.Tracks[0].Clips[0];
        Assert.Equal(Ease.InOutSine, clip.BlendInCurve);
        Assert.Equal(CurveExtrapolation.Loop, clip.PostExtrapolation);
    }

    /// <summary>A clip extrapolates with the curve modes; no extrapolation is the key left out.</summary>
    [Theory]
    [InlineData("None")]
    [InlineData("Hold")]
    [InlineData("1")]
    public void Load_ExtrapolationThatIsNotACurveMode_Throws(string mode)
    {
        var ex = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(MoveTimeline(("pre_extrapolation", mode)))
        );

        Assert.Equal($"timeline TOML: unknown clip extrapolation mode '{mode}'", ex.Message);
    }

    [Fact]
    public void Load_ExtrapolationLeftOut_IsNone()
    {
        var clip = TimelineTomlLoader.Load(MoveTimeline()).Tracks[0].Clips[0];

        Assert.Null(clip.PreExtrapolation);
        Assert.Null(clip.PostExtrapolation);
    }

    /// <summary>Every curve mode loads; the validator refuses the ones a clip cannot use.</summary>
    [Theory]
    [InlineData("LoopWithOffset", CurveExtrapolation.LoopWithOffset)]
    [InlineData("Linear", CurveExtrapolation.Linear)]
    public void Load_ValueOnlyExtrapolation_LoadsForTheValidatorToRefuse(string name, CurveExtrapolation mode)
    {
        var asset = TimelineTomlLoader.Load(MoveTimeline(("post_extrapolation", name)));

        Assert.Equal(mode, asset.Tracks[0].Clips[0].PostExtrapolation);
        Assert.Contains(TimelineValidator.Validate(asset), d => d.Code == "ExtrapolationModeNotForClips");
    }

    [Theory]
    [InlineData("1")]
    [InlineData("Transform3DPosition, Transform3DRotation")]
    public void Load_TrackTypeThatIsNotABuiltInName_Throws(string type)
    {
        var ex = Assert.Throws<FormatException>(() => TimelineTomlLoader.Load(MoveTimeline(type, [])));

        Assert.Equal($"timeline TOML: unknown track type '{type}'", ex.Message);
    }

    [Fact]
    public void Load_MarkerTypeThatIsNotABuiltInName_Throws()
    {
        var ex = Assert.Throws<FormatException>(() =>
            TimelineTomlLoader.Load(
                Timeline(
                    ("duration", 1.0),
                    ("markers", new List<object> { Tbl(("id", "End"), ("type", "1"), ("time", 0.5)) })
                )
            )
        );

        Assert.Equal("timeline TOML: unknown marker type '1'", ex.Message);
    }

    private static Dictionary<string, object?> MoveTimeline(params (string Key, object? Value)[] clipEntries) =>
        MoveTimeline("Transform3DPosition", clipEntries);

    private static Dictionary<string, object?> MoveTimeline(string trackType, (string Key, object? Value)[] clipEntries)
    {
        var clip = Tbl(
            ("id", "Move"),
            ("start", 0.0),
            ("duration", 1.0),
            ("keyframes", new List<object> { Tbl(("time", 0.0), ("value", new List<object> { 0.0, 0.0, 0.0 })) })
        );
        foreach (var (key, value) in clipEntries)
            clip[key] = value;
        return Timeline(
            ("duration", 1.0),
            (
                "tracks",
                new List<object>
                {
                    Tbl(
                        ("id", "T"),
                        ("name", "T"),
                        ("type", trackType),
                        ("binding", "Root"),
                        ("clips", new List<object> { clip })
                    ),
                }
            )
        );
    }

    [Fact]
    public void Load_PingPongExtrapolation_LoadsFromTomlText()
    {
        var document = TimelineTomlText.Parse(
            """
            schema = "acacia.timeline"
            duration = 4.0

            [[bindings]]
            id = "Root"
            kind = "Entity"
            required = true

            [[tracks]]
            id = "T"
            name = "T"
            type = "Transform3DPosition"
            binding = "Root"

            [[tracks.clips]]
            id = "Sway"
            start = 1.0
            duration = 2.0
            pre_extrapolation = "PingPong"
            post_extrapolation = "PingPong"
            keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [1.0, 0.0, 0.0] }]
            """
        );

        var clip = TimelineTomlLoader.Load(document).Tracks[0].Clips[0];

        Assert.Equal(CurveExtrapolation.PingPong, clip.PreExtrapolation);
        Assert.Equal(CurveExtrapolation.PingPong, clip.PostExtrapolation);
    }
}
