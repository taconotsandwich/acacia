using System.Numerics;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the runtime-expressible portion of the timeline validator. Build-time binding /
/// type / method-existence checks land alongside the bindgen component-API integration.
/// </summary>
public class TimelineValidatorTests
{
    private static Curve<Vector3> ZeroCurveVec3 =>
        new(new[] { new CurveKey<Vector3>(0f, Vector3.Zero) }, CurveInterpolation.Linear);

    private static Curve<T> OneKey<T>(T value) => new(new[] { new CurveKey<T>(0f, value) }, CurveInterpolation.Linear);

    private static TrackTypeId BoundId => new(99);
    private static TrackTypeId UnboundId => TrackTypeId.Unbound;

    // ---------------------------------------------------------------------
    // Three-way overlap
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_TwoOverlappingClips_NoError()
    {
        var track = Track("X", BoundId);
        track.AddClip(CurveClip("a", 0f, 3f, ZeroCurveVec3));
        track.AddClip(CurveClip("b", 2f, 3f, ZeroCurveVec3));

        var asset = Asset(10f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
    }

    [Fact]
    public void Validate_ThreeOverlappingClips_ReportsError()
    {
        var track = Track("X", BoundId);
        track.AddClip(CurveClip("a", 0f, 5f, ZeroCurveVec3));
        track.AddClip(CurveClip("b", 1f, 5f, ZeroCurveVec3));
        track.AddClip(CurveClip("c", 2f, 5f, ZeroCurveVec3));

        var asset = Asset(10f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        var error = Assert.Single(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
        Assert.Contains("3 simultaneously overlapping clips", error.Message);
    }

    [Fact]
    public void Validate_BackToBackClipsAtSameInstant_NoError()
    {
        // Boundary case: clip A ends at t=2, clip B starts at t=2. Sorting events with ends
        // before starts at the same time keeps the active count from spuriously hitting 3
        // when only two clips overlap elsewhere.
        var track = Track("X", BoundId);
        track.AddClip(CurveClip("a", 0f, 2f, ZeroCurveVec3));
        track.AddClip(CurveClip("b", 2f, 2f, ZeroCurveVec3));
        track.AddClip(CurveClip("c", 3f, 2f, ZeroCurveVec3)); // overlaps the second

        var asset = Asset(10f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
    }

    // ---------------------------------------------------------------------
    // Zero-duration value-track clip warning
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_ZeroDurationCurveClip_WarnsButDoesNotError()
    {
        var track = Track("X", BoundId);
        track.AddClip(CurveClip("zero", 1f, 0f, ZeroCurveVec3));

        var asset = Asset(5f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Warning && d.Message.Contains("zero duration on a value track")
        );
    }

    [Fact]
    public void Validate_ZeroDurationCurveClipOfAnyValueType_Warns()
    {
        // Curve clips are recognized without a list of closed types, so every value type
        // (including ones without a sampler) counts as a value track.
        TimelineClip[] clips =
        {
            CurveClip("vec2", 1f, 0f, OneKey(Vector2.One)),
            CurveClip("vec4", 1f, 0f, OneKey(Vector4.One)),
            CurveClip("color", 1f, 0f, OneKey(Color.White)),
            CurveClip("double", 1f, 0f, OneKey(1d)),
        };

        foreach (var clip in clips)
        {
            var track = Track("X", BoundId);
            track.AddClip(clip);
            var diagnostics = TimelineValidator.Validate(Asset(5f, new[] { track }));
            Assert.Contains(diagnostics, d =>
                d.Severity == TimelineDiagnosticSeverity.Warning
                && d.Code == "ZeroDurationValueClip"
                && d.ClipId == clip.Id
            );
        }
    }

    [Fact]
    public void Validate_ZeroDurationMethodCallClip_DoesNotWarn()
    {
        // Method-call clips are intentionally zero-duration; they should not be flagged.
        var track = Track("X", BoundId);
        track.AddClip(MethodCallClip("call", 2f, "C", "M"));

        var asset = Asset(5f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Message.Contains("zero duration"));
    }

    // ---------------------------------------------------------------------
    // Unbound TrackTypeId error
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_UnboundTrackTypeId_EmitsError()
    {
        var track = Track("Mystery", UnboundId);
        var asset = Asset(1f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Error && d.Message.Contains("unbound TrackTypeId")
        );
    }

    [Fact]
    public void GeneratedValidator_DelegatesToTimelineValidator()
    {
        var track = Track("Mystery", UnboundId);
        var asset = Asset(1f, new[] { track });

        var diagnostics = GeneratedTimelineValidator.Validate(asset);

        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Error && d.Message.Contains("unbound TrackTypeId")
        );
    }

    // ---------------------------------------------------------------------
    // Markers past timeline end
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_MarkerPastDuration_EmitsWarning()
    {
        var asset = Asset(duration: 2f, tracks: Array.Empty<TimelineTrack>(), markers: new[] { Marker("TooLate", 5f) });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Warning && d.Message.Contains("past the timeline duration")
        );
    }

    [Fact]
    public void Validate_MarkerAtDuration_DoesNotWarn()
    {
        // Markers fire on previous_t < s <= current_t. A marker at duration
        // fires exactly when playback reaches the end.
        var asset = Asset(duration: 5f, tracks: Array.Empty<TimelineTrack>(), markers: new[] { Marker("AtEnd", 5f) });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Message.Contains("past the timeline duration"));
    }

    // ---------------------------------------------------------------------
    // Clean asset
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_WellFormedAsset_ProducesNoDiagnostics()
    {
        var track = Track("Move", BoundId);
        track.AddClip(CurveClip("a", 0f, 2f, ZeroCurveVec3));
        track.AddClip(CurveClip("b", 2.5f, 2f, ZeroCurveVec3));

        var asset = Asset(duration: 10f, tracks: new[] { track }, markers: new[] { Marker("Begin", 1f) });

        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void Validate_MissingRequiredBinding_EmitsError()
    {
        var track = Track("Move", BoundId);
        var asset = Asset(1f, new[] { track });

        var diagnostics = TimelineValidator.Validate(asset, new TimelineBindingSet());

        Assert.Contains(diagnostics, d => d.Code == "MissingBinding" && d.BindingId == RootBindingId);
    }

    [Fact]
    public void Validate_ClipBindingReference_UnknownBindingEmitsError()
    {
        var track = Track("Control", BoundId);
        track.AddClip(
            new TimelineControlClip(
                new TimelineClipId("Enable"),
                0f,
                1f,
                new TimelineBindingId("Missing"),
                TimelineControlMode.EnableEntity
            )
        );
        var asset = Asset(1f, new[] { track });

        var diagnostics = TimelineValidator.Validate(asset);

        Assert.Contains(diagnostics, d =>
            d.Code == "UnknownClipBinding" && d.BindingId == new TimelineBindingId("Missing")
        );
    }

    [Fact]
    public void Validate_ClipBindingReference_WrongKindEmitsError()
    {
        var track = Track("Control", BoundId);
        track.AddClip(
            new TimelineControlClip(
                new TimelineClipId("Enable"),
                0f,
                1f,
                new TimelineBindingId("Prefab"),
                TimelineControlMode.EnableEntity
            )
        );
        var asset = Asset(
            duration: 1f,
            tracks: new[] { track },
            bindings: new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(new TimelineBindingId("Prefab"), TimelineBindingKind.Asset, Required: true),
            }
        );

        var diagnostics = TimelineValidator.Validate(asset);

        Assert.Contains(diagnostics, d =>
            d.Code == "InvalidClipBindingKind" && d.BindingId == new TimelineBindingId("Prefab")
        );
    }

    [Fact]
    public void Validate_NestedTimelineClip_RequiresTimeControlBinding()
    {
        var nestedBinding = new TimelineBindingId("Intro");
        var track = Track("Nested", BoundId);
        track.AddClip(new TimelineNestedTimelineClip(new TimelineClipId("IntroClip"), 0f, 1f, nestedBinding));
        var asset = Asset(
            duration: 1f,
            tracks: new[] { track },
            bindings: new[]
            {
                RootBindingSlot,
                new TimelineBindingSlot(nestedBinding, TimelineBindingKind.Timeline, Required: true),
            }
        );

        var diagnostics = TimelineValidator.Validate(asset);

        Assert.Contains(diagnostics, d => d.Code == "InvalidClipBindingKind" && d.BindingId == nestedBinding);
    }

    [Fact]
    public void Validate_GroupReferencesUnknownTrack_EmitsError()
    {
        var asset = Asset(
            duration: 1f,
            groups: new[] { Group("Group", "Group", new[] { new TimelineTrackId("Missing") }) }
        );

        var diagnostics = TimelineValidator.Validate(asset);

        Assert.Contains(diagnostics, d => d.Code == "UnknownGroupTrack" && d.TrackId == new TimelineTrackId("Missing"));
    }

    // ---------------------------------------------------------------------
    // Discrete values
    // ---------------------------------------------------------------------

    [Theory]
    [InlineData(CurveInterpolation.Linear)]
    [InlineData(CurveInterpolation.CubicSpline)]
    public void Validate_DiscreteClipThatDoesNotStep_EmitsErrorNamingTrackAndClip(CurveInterpolation mode)
    {
        // Only code builds these; a document's discrete clips always load as Step.
        TimelineClip[] clips =
        {
            CurveClip("lit", 0f, 1f, Keys(mode, false, true)),
            CurveClip("level", 1f, 1f, Keys(mode, 1, 2)),
            CurveClip("mode", 2f, 1f, Keys(mode, PropertyTrackLampMode.Off, PropertyTrackLampMode.On)),
            CurveClip(
                "glow",
                3f,
                1f,
                Keys(
                    mode,
                    AssetRef<PropertyTrackGlow>.Empty,
                    AssetRef<PropertyTrackGlow>.Parse("5f0c6a52-3d1e-4b8a-9c47-2e61d0f3a9b1")
                )
            ),
        };
        var track = Track("lane-1", BoundId, name: "Lamp keys");
        foreach (var clip in clips)
            track.AddClip(clip);

        var errors = TimelineValidator
            .Validate(Asset(5f, new[] { track }))
            .Where(d => d.Code == "DiscreteClipNotStepped")
            .ToList();

        Assert.Equal(clips.Length, errors.Count);
        foreach (var (clip, error) in clips.Zip(errors))
        {
            Assert.Equal(TimelineDiagnosticSeverity.Error, error.Severity);
            Assert.Equal(track.Id, error.TrackId);
            Assert.Equal(clip.Id, error.ClipId);
            Assert.Contains($"track 'Lamp keys' clip '{clip.Id}'", error.Message);
            Assert.Contains($"'{mode}' interpolation", error.Message);
        }
    }

    [Fact]
    public void Validate_SteppedDiscreteClipsAndInterpolatedContinuousClip_NoDiscreteError()
    {
        var track = Track("lane-1", BoundId, name: "Lamp keys");
        track.AddClip(CurveClip("lit", 0f, 1f, Keys(CurveInterpolation.Step, false, true)));
        track.AddClip(
            CurveClip(
                "mode",
                1f,
                1f,
                Keys(CurveInterpolation.Step, PropertyTrackLampMode.Off, PropertyTrackLampMode.Blinking)
            )
        );
        track.AddClip(CurveClip("fade", 2f, 1f, Keys(CurveInterpolation.Linear, 0f, 1f)));

        var diagnostics = TimelineValidator.Validate(Asset(5f, new[] { track }));
        Assert.DoesNotContain(diagnostics, d => d.Code == "DiscreteClipNotStepped");
    }

    private static Curve<T> Keys<T>(CurveInterpolation mode, T first, T second) =>
        new(new[] { new CurveKey<T>(0f, first), new CurveKey<T>(0.5f, second) }, mode);

    // ---------------------------------------------------------------------
    // Extrapolation (gap conflicts: TimelineExtrapolationTests)
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_PostExtrapolationWithBlendOut_EmitsErrorNamingTrackAndClip()
    {
        var clip = CurveClip("rise", 1f, 2f, ZeroCurveVec3);
        clip.PostExtrapolation = CurveExtrapolation.Clamp;
        clip.BlendOutDuration = 0.5f;

        var error = SingleExtrapolationError(clip, "ExtrapolationWithBlendRamp");
        Assert.Contains("track 'Lane' clip 'rise'", error.Message);
        Assert.Contains("post-extrapolation 'Clamp' and a blend-out ramp", error.Message);
    }

    [Fact]
    public void Validate_PreExtrapolationWithBlendIn_EmitsErrorNamingTrackAndClip()
    {
        var clip = CurveClip("rise", 1f, 2f, ZeroCurveVec3);
        clip.PreExtrapolation = CurveExtrapolation.Loop;
        clip.BlendInDuration = 0.5f;

        var error = SingleExtrapolationError(clip, "ExtrapolationWithBlendRamp");
        Assert.Contains("track 'Lane' clip 'rise'", error.Message);
        Assert.Contains("pre-extrapolation 'Loop' and a blend-in ramp", error.Message);
    }

    [Fact]
    public void Validate_RampsOnSidesNoClipFillsFrom_NoError()
    {
        // Nothing precedes time 0, so 'lead' never fills a gap before it and its blend-in
        // stands; 'next' ramps on both sides but leaves the gap before it to 'lead'.
        var lead = CurveClip("lead", 0f, 2f, ZeroCurveVec3);
        lead.PreExtrapolation = CurveExtrapolation.Clamp;
        lead.PostExtrapolation = CurveExtrapolation.Loop;
        lead.BlendInDuration = 0.5f;
        var next = CurveClip("next", 4f, 2f, ZeroCurveVec3);
        next.BlendInDuration = 0.5f;
        next.BlendOutDuration = 0.5f;
        var track = Track("Lane", BoundId);
        track.AddClip(lead);
        track.AddClip(next);

        var diagnostics = TimelineValidator.Validate(Asset(10f, new[] { track }));
        Assert.DoesNotContain(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
    }

    [Theory]
    [InlineData("activation")]
    [InlineData("override")]
    [InlineData("method call")]
    public void Validate_ExtrapolationOnNonCurveClip_EmitsErrorNamingTrackAndClip(string kind)
    {
        TimelineClip clip = kind switch
        {
            "activation" => ActivationClip("show", 1f, 2f),
            "override" => AnimationOverrideClip("show", 1f, 2f, OneKey(1f), "Speed"),
            _ => MethodCallClip("show", 1f, "Door", "Open"),
        };
        clip.PostExtrapolation = CurveExtrapolation.Clamp;

        var error = SingleExtrapolationError(clip, "ExtrapolationOnNonCurveClip");
        Assert.Contains("track 'Lane' clip 'show'", error.Message);
        Assert.Contains("not a curve clip", error.Message);
    }

    [Theory]
    [InlineData(0f, 1f)]
    [InlineData(2f, 0f)]
    [InlineData(2f, -1f)]
    public void Validate_ExtrapolationOnZeroLengthCurveClip_EmitsErrorNamingTrackAndClip(float duration, float speed)
    {
        var clip = CurveClip("blink", 1f, duration, ZeroCurveVec3);
        clip.SpeedMultiplier = speed;
        clip.PreExtrapolation = CurveExtrapolation.PingPong;

        var error = SingleExtrapolationError(clip, "ExtrapolationOnZeroLengthClip");
        Assert.Contains("track 'Lane' clip 'blink'", error.Message);
        Assert.Contains($"duration {duration} x speed {speed}", error.Message);
    }

    [Theory]
    [InlineData(CurveExtrapolation.LoopWithOffset, false)]
    [InlineData(CurveExtrapolation.LoopWithOffset, true)]
    [InlineData(CurveExtrapolation.Linear, false)]
    [InlineData(CurveExtrapolation.Linear, true)]
    public void Validate_ValueOnlyExtrapolationOnClip_EmitsErrorNamingTheSideAndMode(
        CurveExtrapolation mode,
        bool after
    )
    {
        var clip = CurveClip("rise", 1f, 2f, ZeroCurveVec3);
        if (after)
            clip.PostExtrapolation = mode;
        else
            clip.PreExtrapolation = mode;

        var error = SingleExtrapolationError(clip, "ExtrapolationModeNotForClips");
        Assert.Contains("track 'Lane' clip 'rise'", error.Message);
        Assert.Contains($"{(after ? "post" : "pre")}-extrapolation '{mode}', which a clip cannot use", error.Message);
        Assert.Contains("use Clamp, Loop or PingPong", error.Message);
    }

    [Theory]
    [InlineData(CurveExtrapolation.Clamp)]
    [InlineData(CurveExtrapolation.Loop)]
    [InlineData(CurveExtrapolation.PingPong)]
    public void Validate_TimeMappingExtrapolationOnClip_NoError(CurveExtrapolation mode)
    {
        var clip = CurveClip("rise", 1f, 2f, ZeroCurveVec3);
        clip.PreExtrapolation = mode;
        clip.PostExtrapolation = mode;
        var track = Track("Lane", BoundId);
        track.AddClip(clip);

        var diagnostics = TimelineValidator.Validate(Asset(10f, new[] { track }));
        Assert.DoesNotContain(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
    }

    /// <summary>
    /// Validate a track 'Lane' holding only <paramref name="clip"/> and return its one
    /// extrapolation diagnostic, checked to be an error with <paramref name="code"/> that names
    /// the track and the clip.
    /// </summary>
    private static TimelineValidationDiagnostic SingleExtrapolationError(TimelineClip clip, string code)
    {
        var track = Track("Lane", BoundId);
        track.AddClip(clip);

        var diagnostics = TimelineValidator.Validate(Asset(10f, new[] { track }));

        var error = Assert.Single(diagnostics, d => d.Code.StartsWith("Extrapolation", StringComparison.Ordinal));
        Assert.Equal(code, error.Code);
        Assert.Equal(TimelineDiagnosticSeverity.Error, error.Severity);
        Assert.Equal(track.Id, error.TrackId);
        Assert.Equal(clip.Id, error.ClipId);
        return error;
    }
}
