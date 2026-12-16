namespace Acacia.Engine.Timeline;

internal static partial class TimelineValidator
{
    /// <summary>
    /// Detect any time point at which three or more clips on a track overlap. Algorithm:
    /// sort clip boundary events (start = +1, end = -1) and sweep; if the active count ever
    /// exceeds 2 the configuration is rejected.
    /// </summary>
    private static void ValidateClipOverlap(TimelineTrack track, List<TimelineValidationDiagnostic> diagnostics)
    {
        if (track.Clips.Count < 3)
            return;

        var events = new List<(float Time, int Delta, int ClipIndex)>(track.Clips.Count * 2);
        for (int c = 0; c < track.Clips.Count; c++)
        {
            var clip = track.Clips[c];
            if (clip.Duration <= 0f)
                continue; // instant events do not occupy a range
            events.Add((clip.StartTime, +1, c));
            events.Add((clip.EndTime, -1, c));
        }
        if (events.Count < 6)
            return; // need at least 3 starts to overlap

        // Sort by time; on ties, ends (-1) come first so the active count never spuriously
        // peaks when one clip ends at the same instant another begins.
        events.Sort(
            (a, b) =>
            {
                int t = a.Time.CompareTo(b.Time);
                return t != 0 ? t : a.Delta.CompareTo(b.Delta);
            }
        );

        int active = 0;
        foreach (var (time, delta, _) in events)
        {
            active += delta;
            if (active >= 3)
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "ClipOverlapLimit",
                        $"track '{track.Id}' has {active} simultaneously overlapping clips at t={time}; the sampler "
                            + "caps overlap at two",
                        TrackId: track.Id
                    )
                );
                return; // one error per track is enough; further events are redundant noise
            }
        }
    }

    /// <summary>
    /// Zero-duration clips on value tracks produce no visible effect and
    /// are a build-time warning. Activation tracks are not considered value tracks here.
    /// </summary>
    private static void ValidateZeroDurationClips(TimelineTrack track, List<TimelineValidationDiagnostic> diagnostics)
    {
        bool isValueTrack = TrackHasCurveClip(track);
        if (!isValueTrack)
            return;

        for (int c = 0; c < track.Clips.Count; c++)
        {
            var clip = track.Clips[c];
            if (clip.Duration > 0f)
                continue;
            // Method-call clips are intentionally zero-duration; only flag genuinely useless cases.
            if (clip is TimelineMethodCallClip)
                continue;

            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Warning,
                    "ZeroDurationValueClip",
                    $"track '{track.Id}' clip '{clip.Id}' has zero duration on a value track; it will produce no "
                        + "visible effect",
                    TrackId: track.Id,
                    ClipId: clip.Id
                )
            );
        }
    }

    private static bool TrackHasCurveClip(TimelineTrack track)
    {
        foreach (var clip in track.Clips)
        {
            if (clip is ITimelineCurveClip)
                return true;
        }
        return false;
    }

    /// <summary>
    /// Extrapolation is sampled only on curve clips with a positive local length, so authoring
    /// it on any other clip is an error instead of being ignored. Each gap between clip ranges
    /// is then checked for the clips that fill it.
    /// </summary>
    private static void ValidateExtrapolation(TimelineTrack track, List<TimelineValidationDiagnostic> diagnostics)
    {
        foreach (var clip in track.Clips)
        {
            if (clip.PreExtrapolation == ClipExtrapolation.None && clip.PostExtrapolation == ClipExtrapolation.None)
                continue;
            if (TimelineSampler.CanExtrapolate(clip))
                continue;

            bool isCurve = clip is ITimelineCurveClip;
            string reason = isCurve
                ? $"its local length (duration {clip.Duration} x speed {clip.SpeedMultiplier}) is not positive"
                : "it is not a curve clip; only curve clips extrapolate";
            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    isCurve ? "ExtrapolationOnZeroLengthClip" : "ExtrapolationOnNonCurveClip",
                    $"track '{track.Id}' clip '{clip.Id}' sets extrapolation (pre '{clip.PreExtrapolation}', post "
                        + $"'{clip.PostExtrapolation}') but {reason}",
                    TrackId: track.Id,
                    ClipId: clip.Id
                )
            );
        }

        // Gaps in start order; the stable sort keeps authored order among equal starts. Time
        // before 0 is never sampled, so a gap that ends by then is skipped.
        float coveredUntil = float.NegativeInfinity;
        foreach (var clip in track.Clips.Where(static c => c.Duration > 0f).OrderBy(static c => c.StartTime))
        {
            if (clip.StartTime > coveredUntil && clip.StartTime > 0f)
                ValidateGapFill(track, coveredUntil, clip.StartTime, diagnostics);
            coveredUntil = MathF.Max(coveredUntil, clip.EndTime);
        }
        ValidateGapFill(track, coveredUntil, float.PositiveInfinity, diagnostics);
    }

    /// <summary>
    /// The gap <c>[gapStart, gapEnd)</c> is filled by the clips ending at its start through
    /// post-extrapolation and the clips starting at its end through pre-extrapolation. At most
    /// one may fill it, and a filler must not ramp its weight on the side facing the gap: the
    /// ramp would reach 0 at the clip edge and the extrapolated weight would snap back to 1.
    /// </summary>
    private static void ValidateGapFill(
        TimelineTrack track,
        float gapStart,
        float gapEnd,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        var fillers = new List<(TimelineClip Clip, bool After)>();
        foreach (var clip in track.Clips)
            if (clip.EndTime == gapStart && TimelineSampler.ExtrapolatesAfter(clip))
                fillers.Add((clip, true));
        foreach (var clip in track.Clips)
            if (clip.StartTime == gapEnd && TimelineSampler.ExtrapolatesBefore(clip))
                fillers.Add((clip, false));

        foreach (var (clip, after) in fillers)
        {
            if ((after ? clip.BlendOutDuration : clip.BlendInDuration) <= 0f)
                continue;
            var mode = after ? clip.PostExtrapolation : clip.PreExtrapolation;
            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    "ExtrapolationWithBlendRamp",
                    $"track '{track.Id}' clip '{clip.Id}' has {Side(after)} '{mode}' and a blend-"
                        + $"{(after ? "out" : "in")} ramp on the same side; the weight would fall to 0 at the clip "
                        + "edge and snap back to 1",
                    TrackId: track.Id,
                    ClipId: clip.Id
                )
            );
        }

        if (fillers.Count < 2)
            return;
        // The first filler is the one playback samples; name the one it overrides as the clip.
        var (first, firstAfter) = fillers[0];
        var (second, secondAfter) = fillers[1];
        diagnostics.Add(
            new(
                TimelineDiagnosticSeverity.Error,
                "ExtrapolationGapConflict",
                $"track '{track.Id}' clips '{first.Id}' ({Side(firstAfter)}) and '{second.Id}' ({Side(secondAfter)}) "
                    + $"both fill the gap at t={MathF.Max(gapStart, 0f)}; only one clip may extrapolate into a gap",
                TrackId: track.Id,
                ClipId: second.Id
            )
        );
    }

    private static string Side(bool after) => after ? "post-extrapolation" : "pre-extrapolation";

    /// <summary>
    /// A discrete value always plays stepped, so a clip built in code with another interpolation
    /// mode would not play as authored. Loaded documents cannot produce one.
    /// </summary>
    private static void ValidateDiscreteInterpolation(
        TimelineTrack track,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        foreach (var clip in track.Clips)
        {
            if (
                clip is not ITimelineCurveClip { IsDiscrete: true } curve
                || curve.Interpolation == CurveInterpolation.Step
            )
                continue;
            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    "DiscreteClipNotStepped",
                    $"track '{track.Name}' clip '{clip.Id}' keys a discrete value with '{curve.Interpolation}' "
                        + "interpolation; discrete values only step",
                    TrackId: track.Id,
                    ClipId: clip.Id
                )
            );
        }
    }
}
