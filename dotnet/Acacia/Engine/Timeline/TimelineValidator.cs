namespace Acacia.Engine.Timeline;

/// <summary>
/// Severity of a <see cref="TimelineValidationDiagnostic"/>.
/// </summary>
public enum TimelineDiagnosticSeverity : byte
{
    /// <summary>Spec violation that breaks playback or evaluation. Should fail loud.</summary>
    Error = 0,
    /// <summary>Authoring smell that does not break playback but produces nothing useful.</summary>
    Warning = 1,
}

/// <summary>
/// A single validator finding. <see cref="TrackIndex"/> is -1 when the issue is timeline-wide
/// rather than scoped to a single track.
/// </summary>
public readonly record struct TimelineValidationDiagnostic(
    TimelineDiagnosticSeverity Severity,
    string Message,
    int TrackIndex = -1);

/// <summary>
/// Runtime-expressible checks for a <see cref="TimelineAsset"/>. The build-time validator that
/// the generated <c>GeneratedTimelineValidator</c> represents will eventually call into this
/// for the checks that don't need the component-API model; binding-validity and method-
/// existence checks need build-pipeline integration with the component registry and land
/// alongside that work.
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 7. Implemented checks:
/// </para>
/// <list type="bullet">
/// <item><description><strong>Three-way overlap</strong> (Error) -- within any track, at most
/// two clips may overlap at any point in time. A third overlapping clip breaks the sampler's
/// two-clip crossfade contract and is rejected.</description></item>
/// <item><description><strong>Zero-duration clip on a value track</strong> (Warning) --
/// spec section 5.4 calls these out because they produce no visible effect.</description></item>
/// <item><description><strong>Unbound track</strong> (Warning) -- a track whose
/// <see cref="TrackTypeId"/> has no registered factory will be skipped at runtime; flagging
/// up-front prevents silent loss of authoring intent.</description></item>
/// <item><description><strong>Signal outside timeline duration</strong> (Warning) -- a
/// signal whose time exceeds the asset's duration cannot fire in <see cref="WrapMode.Once"/>
/// playback.</description></item>
/// </list>
/// <para>
/// Deferred to the build-time pipeline (need component API model):
/// </para>
/// <list type="bullet">
/// <item><description>Binding validity: every track's target component + property must exist.</description></item>
/// <item><description>Type compatibility: the curve value type must match the target property type.</description></item>
/// <item><description>Method-call target validity: the named method exists and returns <c>void</c>.</description></item>
/// </list>
/// </remarks>
public static class TimelineValidator
{
    /// <summary>Run every check against <paramref name="asset"/>, in stable order.</summary>
    public static IReadOnlyList<TimelineValidationDiagnostic> Validate(TimelineAsset asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        var diagnostics = new List<TimelineValidationDiagnostic>();

        ValidateTracks(asset, diagnostics);
        ValidateSignals(asset, diagnostics);

        return diagnostics;
    }

    private static void ValidateTracks(TimelineAsset asset, List<TimelineValidationDiagnostic> diagnostics)
    {
        for (int i = 0; i < asset.Tracks.Count; i++)
        {
            var track = asset.Tracks[i];

            if (track.TypeId.IsUnbound)
            {
                diagnostics.Add(new(
                    TimelineDiagnosticSeverity.Warning,
                    $"track '{track.Name}' has an unbound TrackTypeId; the runtime will skip it",
                    TrackIndex: i));
            }

            ValidateClipOverlap(track, i, diagnostics);
            ValidateZeroDurationClips(track, i, diagnostics);
        }
    }

    /// <summary>
    /// Detect any time point at which three or more clips on a track overlap. Algorithm:
    /// sort clip boundary events (start = +1, end = -1) and sweep; if the active count ever
    /// exceeds 2 the configuration is rejected.
    /// </summary>
    private static void ValidateClipOverlap(
        TimelineTrack track, int trackIndex, List<TimelineValidationDiagnostic> diagnostics)
    {
        if (track.Clips.Count < 3) return;

        var events = new List<(float Time, int Delta, int ClipIndex)>(track.Clips.Count * 2);
        for (int c = 0; c < track.Clips.Count; c++)
        {
            var clip = track.Clips[c];
            if (clip.Duration <= 0f) continue;          // instant events do not occupy a range
            events.Add((clip.StartTime, +1, c));
            events.Add((clip.EndTime, -1, c));
        }
        if (events.Count < 6) return;                    // need at least 3 starts to overlap

        // Sort by time; on ties, ends (-1) come first so the active count never spuriously
        // peaks when one clip ends at the same instant another begins.
        events.Sort((a, b) =>
        {
            int t = a.Time.CompareTo(b.Time);
            return t != 0 ? t : a.Delta.CompareTo(b.Delta);
        });

        int active = 0;
        foreach (var (time, delta, _) in events)
        {
            active += delta;
            if (active >= 3)
            {
                diagnostics.Add(new(
                    TimelineDiagnosticSeverity.Error,
                    $"track '{track.Name}' has {active} simultaneously overlapping clips at t={time}; the sampler caps overlap at two",
                    TrackIndex: trackIndex));
                return; // one error per track is enough; further events are redundant noise
            }
        }
    }

    /// <summary>
    /// Spec section 5.4: zero-duration clips on value tracks produce no visible effect and
    /// are a build-time warning. Activation tracks are not considered value tracks here.
    /// </summary>
    private static void ValidateZeroDurationClips(
        TimelineTrack track, int trackIndex, List<TimelineValidationDiagnostic> diagnostics)
    {
        bool isValueTrack = TrackHasCurveClip(track);
        if (!isValueTrack) return;

        for (int c = 0; c < track.Clips.Count; c++)
        {
            var clip = track.Clips[c];
            if (clip.Duration > 0f) continue;
            // Method-call clips are intentionally zero-duration; only flag genuinely useless cases.
            if (clip is TimelineMethodCallClip) continue;

            diagnostics.Add(new(
                TimelineDiagnosticSeverity.Warning,
                $"track '{track.Name}' clip #{c} has zero duration on a value track; it will produce no visible effect (spec 5.4)",
                TrackIndex: trackIndex));
        }
    }

    private static bool TrackHasCurveClip(TimelineTrack track)
    {
        foreach (var clip in track.Clips)
        {
            if (clip is TimelineCurveClip<float>
                or TimelineCurveClip<System.Numerics.Vector3>
                or TimelineCurveClip<System.Numerics.Quaternion>)
                return true;
        }
        return false;
    }

    private static void ValidateSignals(TimelineAsset asset, List<TimelineValidationDiagnostic> diagnostics)
    {
        for (int i = 0; i < asset.Signals.Count; i++)
        {
            var s = asset.Signals[i];
            if (s.Time > asset.Duration)
            {
                diagnostics.Add(new(
                    TimelineDiagnosticSeverity.Warning,
                    $"signal '{s.Name}' at t={s.Time} is past the timeline duration {asset.Duration}; it will never fire in Once mode"));
            }
        }
    }
}
