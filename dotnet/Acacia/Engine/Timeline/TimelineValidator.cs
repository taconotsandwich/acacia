using Acacia.Engine.Animation;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Runtime-expressible checks for a <see cref="TimelineDefinition"/>. The generated
/// <c>GeneratedTimelineValidator</c> delegates here for checks that don't need the
/// component-API model; binding-validity and method-existence checks require build-pipeline
/// integration with the component registry.
/// </summary>
/// <remarks>
/// <para>
/// Implemented checks:
/// </para>
/// <list type="bullet">
/// <item><description><strong>Three-way overlap</strong> (Error) -- within any track, at most
/// two clips may overlap at any point in time. A third overlapping clip breaks the sampler's
/// two-clip crossfade contract and is rejected.</description></item>
/// <item><description><strong>Zero-duration clip on a value track</strong> (Warning) --
/// these produce no visible effect.</description></item>
/// <item><description><strong>Extrapolation</strong> (Error) -- a clip takes only the modes that
/// map its time (Clamp, Loop, PingPong), only curve clips with a positive local length
/// extrapolate, each gap between clip ranges is filled by at most one clip, and that clip must
/// not ramp its weight on the side facing the gap.</description></item>
/// <item><description><strong>Interpolated discrete value</strong> (Error) -- a curve clip keying
/// <c>bool</c>, <c>int</c>, an enum or an asset reference must use Step interpolation.</description></item>
/// <item><description><strong>Unbound track</strong> (Error) -- a track whose
/// <see cref="TrackTypeId"/> has no registered factory cannot dispatch at runtime.</description></item>
/// <item><description><strong>Marker outside timeline duration</strong> (Warning) -- a
/// marker whose time exceeds the asset's duration cannot fire in <see cref="LoopMode.Once"/>
/// playback.</description></item>
/// </list>
/// <para>
/// Deferred to the build-time pipeline (need component API model):
/// </para>
/// <list type="bullet">
/// <item><description>Binding validity: every track's target component + property must exist.</description></item>
/// <item><description>Type compatibility: the curve value type must match the target property
/// type.</description></item>
/// <item><description>Method-call target validity: the named method exists and returns
/// <c>void</c>.</description></item>
/// </list>
/// </remarks>
internal static partial class TimelineValidator
{
    /// <summary>
    /// Run every check against <paramref name="asset"/>, in stable order. Clip checks use
    /// fresh binders from <see cref="TimelineRegistry"/>; a <see cref="TimelinePlayer"/>
    /// validates with the binders it owns instead.
    /// </summary>
    public static IReadOnlyList<TimelineValidationDiagnostic> Validate(TimelineDefinition asset)
    {
        ArgumentNullException.ThrowIfNull(asset);
        return Validate(asset, TimelineRegistry.CreateBinders(asset));
    }

    /// <summary>Run asset validation plus binding-set completeness checks.</summary>
    public static IReadOnlyList<TimelineValidationDiagnostic> Validate(
        TimelineDefinition asset,
        TimelineBindingSet bindings
    )
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(bindings);
        return Validate(asset, bindings, TimelineRegistry.CreateBinders(asset));
    }

    /// <summary>
    /// Run every check against <paramref name="asset"/>, validating clips with the caller's
    /// <paramref name="binders"/>, indexed like <see cref="TimelineDefinition.Tracks"/>. A null
    /// entry skips that track's binder clip checks.
    /// </summary>
    internal static IReadOnlyList<TimelineValidationDiagnostic> Validate(
        TimelineDefinition asset,
        IReadOnlyList<ITrackBinder?> binders
    )
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(binders);
        if (binders.Count != asset.Tracks.Count)
            throw new ArgumentException(
                $"expected {asset.Tracks.Count} track binders, got {binders.Count}",
                nameof(binders)
            );
        var diagnostics = new List<TimelineValidationDiagnostic>();

        ValidateBindingSlots(asset, diagnostics);
        ValidateTracks(asset, binders, diagnostics);
        ValidateGroups(asset, diagnostics);
        ValidateMarkers(asset, diagnostics);

        return diagnostics;
    }

    /// <summary>Run binder-aware asset validation plus binding-set completeness checks.</summary>
    internal static IReadOnlyList<TimelineValidationDiagnostic> Validate(
        TimelineDefinition asset,
        TimelineBindingSet bindings,
        IReadOnlyList<ITrackBinder?> binders
    )
    {
        ArgumentNullException.ThrowIfNull(bindings);
        var diagnostics = new List<TimelineValidationDiagnostic>(Validate(asset, binders));
        ValidateBindings(asset, bindings, diagnostics);
        return diagnostics;
    }

    private static void ValidateBindingSlots(TimelineDefinition asset, List<TimelineValidationDiagnostic> diagnostics)
    {
        var bindingIds = new HashSet<TimelineBindingId>();
        foreach (var binding in asset.Bindings)
        {
            if (bindingIds.Add(binding.Id))
                continue;
            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    "DuplicateBindingId",
                    $"timeline has duplicate binding id '{binding.Id}'",
                    BindingId: binding.Id
                )
            );
        }
    }

    private static void ValidateTracks(
        TimelineDefinition asset,
        IReadOnlyList<ITrackBinder?> binders,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        var bindingKinds = asset.Bindings.ToDictionary(static b => b.Id, static b => b.Kind);
        var trackIds = new HashSet<TimelineTrackId>();
        for (int i = 0; i < asset.Tracks.Count; i++)
        {
            var track = asset.Tracks[i];

            if (!trackIds.Add(track.Id))
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "DuplicateTrackId",
                        $"timeline has duplicate track id '{track.Id}'",
                        TrackId: track.Id
                    )
                );
            }

            if (!bindingKinds.TryGetValue(track.BindingId, out var bindingKind))
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "UnknownBinding",
                        $"track '{track.Id}' references unknown binding '{track.BindingId}'",
                        TrackId: track.Id,
                        BindingId: track.BindingId
                    )
                );
            }
            else if (bindingKind != TimelineBindingKind.Entity)
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "InvalidTrackBindingKind",
                        $"track '{track.Id}' binding '{track.BindingId}' is '{bindingKind}', but tracks currently "
                            + "require Entity bindings",
                        TrackId: track.Id,
                        BindingId: track.BindingId
                    )
                );
            }

            if (track.TypeId.IsUnbound)
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "UnboundTrackType",
                        $"track '{track.Id}' has an unbound TrackTypeId and cannot dispatch",
                        TrackId: track.Id
                    )
                );
            }

            ValidateDuplicateClipIds(track, diagnostics);
            ValidateClipBindingReferences(track, bindingKinds, diagnostics);
            ValidateClipOverlap(track, diagnostics);
            ValidateZeroDurationClips(track, diagnostics);
            ValidateExtrapolation(track, diagnostics);
            ValidateDiscreteInterpolation(track, diagnostics);
            if (binders[i] is { } binder)
            {
                foreach (var clip in track.Clips)
                {
                    if (binder.ValidateClip(clip) is not { } message)
                        continue;
                    diagnostics.Add(
                        new(
                            TimelineDiagnosticSeverity.Error,
                            "InvalidPropertyClip",
                            $"track '{track.Name}' targeting '{binder.PropertyPath}': {message}",
                            TrackId: track.Id,
                            ClipId: clip.Id,
                            BindingId: track.BindingId
                        )
                    );
                }
            }
        }
    }

    private static void ValidateDuplicateClipIds(TimelineTrack track, List<TimelineValidationDiagnostic> diagnostics)
    {
        var clipIds = new HashSet<TimelineClipId>();
        foreach (var clip in track.Clips)
        {
            if (clipIds.Add(clip.Id))
                continue;
            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    "DuplicateClipId",
                    $"track '{track.Id}' has duplicate clip id '{clip.Id}'",
                    TrackId: track.Id,
                    ClipId: clip.Id
                )
            );
        }
    }

    private static void ValidateClipBindingReferences(
        TimelineTrack track,
        IReadOnlyDictionary<TimelineBindingId, TimelineBindingKind> bindingKinds,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        foreach (var clip in track.Clips)
        {
            switch (clip)
            {
                case TimelineControlClip control:
                    ValidateControlBinding(track, control, bindingKinds, diagnostics);
                    break;
                case TimelineNestedTimelineClip nested:
                    ValidateClipBinding(
                        track,
                        nested.Id,
                        nested.TimelineBindingId,
                        TimelineBindingKind.TimeControl,
                        bindingKinds,
                        diagnostics
                    );
                    break;
                case TimelineCameraCutClip cut:
                    ValidateClipBinding(
                        track,
                        cut.Id,
                        cut.CameraBindingId,
                        TimelineBindingKind.CameraRig,
                        bindingKinds,
                        diagnostics
                    );
                    break;
                case TimelineCameraBlendClip blend:
                    ValidateClipBinding(
                        track,
                        blend.Id,
                        blend.FromCameraBindingId,
                        TimelineBindingKind.CameraRig,
                        bindingKinds,
                        diagnostics
                    );
                    ValidateClipBinding(
                        track,
                        blend.Id,
                        blend.ToCameraBindingId,
                        TimelineBindingKind.CameraRig,
                        bindingKinds,
                        diagnostics
                    );
                    break;
                case TimelinePlayableClip playable:
                    ValidateClipBinding(
                        track,
                        playable.Id,
                        playable.PlayableBindingId,
                        expectedKind: null,
                        bindingKinds,
                        diagnostics
                    );
                    break;
            }
        }
    }

    private static void ValidateControlBinding(
        TimelineTrack track,
        TimelineControlClip clip,
        IReadOnlyDictionary<TimelineBindingId, TimelineBindingKind> bindingKinds,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        TimelineBindingKind expected = clip.Mode switch
        {
            TimelineControlMode.EnableEntity => TimelineBindingKind.Entity,
            TimelineControlMode.SpawnPrefab => TimelineBindingKind.Asset,
            TimelineControlMode.DriveNestedTimeline => TimelineBindingKind.TimeControl,
            TimelineControlMode.DriveTimeControl => TimelineBindingKind.TimeControl,
            _ => TimelineBindingKind.Entity,
        };
        ValidateClipBinding(track, clip.Id, clip.ControlledBindingId, expected, bindingKinds, diagnostics);
    }

    private static void ValidateClipBinding(
        TimelineTrack track,
        TimelineClipId clipId,
        TimelineBindingId bindingId,
        TimelineBindingKind? expectedKind,
        IReadOnlyDictionary<TimelineBindingId, TimelineBindingKind> bindingKinds,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        if (!bindingKinds.TryGetValue(bindingId, out var actualKind))
        {
            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    "UnknownClipBinding",
                    $"track '{track.Id}' clip '{clipId}' references unknown binding '{bindingId}'",
                    TrackId: track.Id,
                    ClipId: clipId,
                    BindingId: bindingId
                )
            );
            return;
        }

        if (expectedKind is not TimelineBindingKind requiredKind || actualKind == requiredKind)
            return;

        diagnostics.Add(
            new(
                TimelineDiagnosticSeverity.Error,
                "InvalidClipBindingKind",
                $"track '{track.Id}' clip '{clipId}' binding '{bindingId}' is '{actualKind}', expected '{requiredKind}"
                    + "'",
                TrackId: track.Id,
                ClipId: clipId,
                BindingId: bindingId
            )
        );
    }

    private static void ValidateMarkers(TimelineDefinition asset, List<TimelineValidationDiagnostic> diagnostics)
    {
        var bindingIds = new HashSet<TimelineBindingId>(asset.Bindings.Select(static b => b.Id));
        var markerIds = new HashSet<TimelineMarkerId>();
        for (int i = 0; i < asset.Markers.Count; i++)
        {
            var marker = asset.Markers[i];
            if (!markerIds.Add(marker.Id))
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "DuplicateMarkerId",
                        $"timeline has duplicate marker id '{marker.Id}'",
                        MarkerId: marker.Id
                    )
                );
            }
            if (marker.TypeId.IsUnbound)
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "UnboundMarkerType",
                        $"marker '{marker.Id}' has an unbound MarkerTypeId and cannot dispatch",
                        MarkerId: marker.Id
                    )
                );
            }
            if (marker.BindingId is TimelineBindingId bindingId && !bindingIds.Contains(bindingId))
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "UnknownMarkerBinding",
                        $"marker '{marker.Id}' references unknown binding '{bindingId}'",
                        BindingId: bindingId,
                        MarkerId: marker.Id
                    )
                );
            }
            if (marker.Time > asset.Duration)
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Warning,
                        "MarkerPastDuration",
                        $"marker '{marker.Id}' at t={marker.Time} is past the timeline duration {asset.Duration}; it "
                            + "will never fire in Once mode",
                        MarkerId: marker.Id
                    )
                );
            }
        }
    }

    private static void ValidateGroups(TimelineDefinition asset, List<TimelineValidationDiagnostic> diagnostics)
    {
        var trackIds = new HashSet<TimelineTrackId>(asset.Tracks.Select(static t => t.Id));
        var groupIds = new HashSet<TimelineGroupId>();
        foreach (var group in asset.Groups)
        {
            if (!groupIds.Add(group.Id))
            {
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "DuplicateGroupId",
                        $"timeline has duplicate group id '{group.Id}'",
                        GroupId: group.Id
                    )
                );
            }

            foreach (var trackId in group.TrackIds)
            {
                if (trackIds.Contains(trackId))
                    continue;
                diagnostics.Add(
                    new(
                        TimelineDiagnosticSeverity.Error,
                        "UnknownGroupTrack",
                        $"group '{group.Id}' references unknown track id '{trackId}'",
                        TrackId: trackId,
                        GroupId: group.Id
                    )
                );
            }
        }
    }

    private static void ValidateBindings(
        TimelineDefinition asset,
        TimelineBindingSet bindings,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        foreach (var slot in asset.Bindings)
        {
            if (!slot.Required)
                continue;
            bool isAssigned = slot.Kind switch
            {
                TimelineBindingKind.Entity => bindings.TryGetEntity(slot.Id, out _),
                TimelineBindingKind.Timeline => bindings.HasTimeline(slot.Id),
                TimelineBindingKind.Asset => bindings.HasAsset(slot.Id),
                TimelineBindingKind.CameraRig => bindings.HasCameraRig(slot.Id),
                TimelineBindingKind.TimeControl => bindings.HasTimeControl(slot.Id),
                _ => false,
            };
            if (isAssigned)
                continue;

            diagnostics.Add(
                new(
                    TimelineDiagnosticSeverity.Error,
                    "MissingBinding",
                    $"required binding '{slot.Id}' is not assigned",
                    BindingId: slot.Id
                )
            );
        }
    }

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
    /// Extrapolation is sampled only in the modes that map a clip's time, and only on curve
    /// clips with a positive local length, so authoring it otherwise is an error instead of being
    /// ignored. Each gap between clip ranges is then checked for the clips that fill it.
    /// </summary>
    private static void ValidateExtrapolation(TimelineTrack track, List<TimelineValidationDiagnostic> diagnostics)
    {
        foreach (var clip in track.Clips)
        {
            if (clip.PreExtrapolation is null && clip.PostExtrapolation is null)
                continue;
            ValidateClipMode(track, clip, after: false, diagnostics);
            ValidateClipMode(track, clip, after: true, diagnostics);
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
                    $"track '{track.Id}' clip '{clip.Id}' sets extrapolation (pre '{Name(clip.PreExtrapolation)}', "
                        + $"post '{Name(clip.PostExtrapolation)}') but {reason}",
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

    private static string Name(CurveExtrapolation? mode) => mode?.ToString() ?? "none";

    /// <summary>
    /// A clip maps its time only. <see cref="CurveExtrapolation.LoopWithOffset"/> and
    /// <see cref="CurveExtrapolation.Linear"/> differ from Loop and Clamp only in the curve values
    /// they give, which a clip's time mapping cannot express, so they are refused and not sampled.
    /// </summary>
    private static void ValidateClipMode(
        TimelineTrack track,
        TimelineClip clip,
        bool after,
        List<TimelineValidationDiagnostic> diagnostics
    )
    {
        if ((after ? clip.PostExtrapolation : clip.PreExtrapolation) is not { } mode)
            return;
        if (TimelineSampler.MapsClipTime(mode))
            return;
        diagnostics.Add(
            new(
                TimelineDiagnosticSeverity.Error,
                "ExtrapolationModeNotForClips",
                $"track '{track.Id}' clip '{clip.Id}' has {Side(after)} '{mode}', which a clip cannot use: a clip's "
                    + "extrapolation maps its time, and LoopWithOffset and Linear change a curve's values; use "
                    + "Clamp, Loop or PingPong",
                TrackId: track.Id,
                ClipId: clip.Id
            )
        );
    }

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
