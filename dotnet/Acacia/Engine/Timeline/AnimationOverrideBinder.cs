namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder for <see cref="TimelineAnimationOverrideClip"/>. While the clip is active,
/// the named <c>AnimationGraph</c> float parameter is driven by the clip's curve; the binder
/// snapshots the pre-override value on enter and restores it on exit so the underlying graph's
/// own parameter resumes once the timeline releases control.
/// </summary>
/// <remarks>
/// <para>
/// Spec: the design notes section 4.4. Hand-written rather than generated because the
/// snapshot/restore lifecycle has no per-track variability.
/// </para>
/// <para>
/// Snapshot storage lives on the clip itself (<see cref="TimelineAnimationOverrideClip.Snapshot"/>)
/// because the same binder instance may evaluate multiple clips on the same track in sequence;
/// keeping the snapshot per-clip avoids cross-talk between back-to-back overrides.
/// </para>
/// </remarks>
public sealed class AnimationOverrideBinder : ITrackBinder<float>
{
    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip) return;
        Apply(entity, overrideClip.Curve.Sample(localTime), overrideClip.ParameterName);
    }

    /// <inheritdoc/>
    public void Apply(EntityRef entity, float value)
    {
        // The ITrackBinder<T>.Apply overload is part of the public contract but in this binder's
        // case the parameter name is needed to make a write. Callers should reach Evaluate
        // instead; Apply with no parameter name is a no-op rather than a guess.
    }

    private static void Apply(EntityRef entity, float value, string parameterName)
    {
        if (entity.Inner.Bits == 0) return;
        var animator = new Node(entity.Inner).Get<Animator3D>();
        if (animator is null) return;
        animator.SetFloatByName(parameterName, value);
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip) return;
        if (entity.Inner.Bits == 0)
        {
            // Test contexts: cannot snapshot, but bookkeeping must still proceed so OnClipExit
            // can detect the "no snapshot was taken" branch.
            overrideClip.Snapshot = null;
            return;
        }

        var animator = new Node(entity.Inner).Get<Animator3D>();
        if (animator is null)
        {
            overrideClip.Snapshot = null;
            return;
        }

        try
        {
            overrideClip.Snapshot = animator.GetFloatByName(overrideClip.ParameterName);
        }
        catch (InvalidOperationException)
        {
            // Parameter does not exist on the graph yet; treat as "nothing to restore." The
            // validator surfaces this as a build-time diagnostic in the validator commit.
            overrideClip.Snapshot = null;
        }
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip) return;
        if (overrideClip.Snapshot is not float snapshotValue) return;

        if (entity.Inner.Bits == 0)
        {
            overrideClip.Snapshot = null;
            return;
        }

        var animator = new Node(entity.Inner).Get<Animator3D>();
        if (animator is null)
        {
            overrideClip.Snapshot = null;
            return;
        }

        try
        {
            animator.SetFloatByName(overrideClip.ParameterName, snapshotValue);
        }
        catch (InvalidOperationException)
        {
            // The parameter was removed mid-playback; silently abandon the restore. The graph
            // is responsible for whatever value lives there now.
        }
        finally
        {
            overrideClip.Snapshot = null;
        }
    }
}
