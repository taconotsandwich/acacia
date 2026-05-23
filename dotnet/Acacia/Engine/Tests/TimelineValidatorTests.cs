using System.Numerics;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests the runtime-expressible portion of the timeline validator. Build-time binding /
/// type / method-existence checks land alongside the bindgen component-API integration.
/// </summary>
public class TimelineValidatorTests
{
    private static AnimationCurve<Vector3> ZeroCurveVec3 =>
        new(new[] { new Keyframe<Vector3>(0f, Vector3.Zero) }, InterpolationMode.Linear);

    private static TrackTypeId BoundId => new(99);
    private static TrackTypeId UnboundId => TrackTypeId.Unbound;

    // ---------------------------------------------------------------------
    // Three-way overlap
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_TwoOverlappingClips_NoError()
    {
        var track = new TimelineTrack("X", BoundId, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(0f, 3f, ZeroCurveVec3));
        track.AddClip(new TimelineCurveClip<Vector3>(2f, 3f, ZeroCurveVec3));

        var asset = new TimelineAsset(10f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
    }

    [Fact]
    public void Validate_ThreeOverlappingClips_ReportsError()
    {
        var track = new TimelineTrack("X", BoundId, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(0f, 5f, ZeroCurveVec3));
        track.AddClip(new TimelineCurveClip<Vector3>(1f, 5f, ZeroCurveVec3));
        track.AddClip(new TimelineCurveClip<Vector3>(2f, 5f, ZeroCurveVec3));

        var asset = new TimelineAsset(10f, new[] { track });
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
        var track = new TimelineTrack("X", BoundId, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(0f, 2f, ZeroCurveVec3));
        track.AddClip(new TimelineCurveClip<Vector3>(2f, 2f, ZeroCurveVec3));
        track.AddClip(new TimelineCurveClip<Vector3>(3f, 2f, ZeroCurveVec3));  // overlaps the second

        var asset = new TimelineAsset(10f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Severity == TimelineDiagnosticSeverity.Error);
    }

    // ---------------------------------------------------------------------
    // Zero-duration value-track clip warning
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_ZeroDurationCurveClip_WarnsButDoesNotError()
    {
        var track = new TimelineTrack("X", BoundId, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(1f, 0f, ZeroCurveVec3));

        var asset = new TimelineAsset(5f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Warning
            && d.Message.Contains("zero duration on a value track"));
    }

    [Fact]
    public void Validate_ZeroDurationMethodCallClip_DoesNotWarn()
    {
        // Method-call clips are intentionally zero-duration; they should not be flagged.
        var track = new TimelineTrack("X", BoundId, ".");
        track.AddClip(new TimelineMethodCallClip(2f, "C", "M"));

        var asset = new TimelineAsset(5f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Message.Contains("zero duration"));
    }

    // ---------------------------------------------------------------------
    // Unbound TrackTypeId warning
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_UnboundTrackTypeId_EmitsWarning()
    {
        var track = new TimelineTrack("Mystery", UnboundId, ".");
        var asset = new TimelineAsset(1f, new[] { track });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Warning
            && d.Message.Contains("unbound TrackTypeId"));
    }

    // ---------------------------------------------------------------------
    // Signals past timeline end
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_SignalPastDuration_EmitsWarning()
    {
        var asset = new TimelineAsset(
            duration: 2f,
            tracks: Array.Empty<TimelineTrack>(),
            signals: new[] { new TimelineSignal(5f, "TooLate") });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Contains(diagnostics, d =>
            d.Severity == TimelineDiagnosticSeverity.Warning
            && d.Message.Contains("past the timeline duration"));
    }

    [Fact]
    public void Validate_SignalAtDuration_DoesNotWarn()
    {
        // Spec section 6: signals fire on previous_t < s <= current_t. A signal AT duration
        // fires exactly when playback reaches the end.
        var asset = new TimelineAsset(
            duration: 5f,
            tracks: Array.Empty<TimelineTrack>(),
            signals: new[] { new TimelineSignal(5f, "AtEnd") });
        var diagnostics = TimelineValidator.Validate(asset);
        Assert.DoesNotContain(diagnostics, d => d.Message.Contains("past the timeline duration"));
    }

    // ---------------------------------------------------------------------
    // Clean asset
    // ---------------------------------------------------------------------

    [Fact]
    public void Validate_WellFormedAsset_ProducesNoDiagnostics()
    {
        var track = new TimelineTrack("Move", BoundId, ".");
        track.AddClip(new TimelineCurveClip<Vector3>(0f, 2f, ZeroCurveVec3));
        track.AddClip(new TimelineCurveClip<Vector3>(2.5f, 2f, ZeroCurveVec3));

        var asset = new TimelineAsset(
            duration: 10f,
            tracks: new[] { track },
            signals: new[] { new TimelineSignal(1f, "Begin") });

        var diagnostics = TimelineValidator.Validate(asset);
        Assert.Empty(diagnostics);
    }
}
