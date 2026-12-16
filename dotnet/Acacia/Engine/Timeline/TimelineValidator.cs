using Acacia.Engine.CompilerServices;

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
/// <item><description><strong>Extrapolation</strong> (Error) -- only curve clips with a positive
/// local length extrapolate, each gap between clip ranges is filled by at most one clip, and
/// that clip must not ramp its weight on the side facing the gap.</description></item>
/// <item><description><strong>Interpolated discrete value</strong> (Error) -- a curve clip keying
/// <c>bool</c>, <c>int</c>, an enum or an asset reference must use Step interpolation.</description></item>
/// <item><description><strong>Unbound track</strong> (Error) -- a track whose
/// <see cref="TrackTypeId"/> has no registered factory cannot dispatch at runtime.</description></item>
/// <item><description><strong>Marker outside timeline duration</strong> (Warning) -- a
/// marker whose time exceeds the asset's duration cannot fire in <see cref="WrapMode.Once"/>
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
}
