using Acacia.Engine.Animation;
using Acacia.Engine.Animation3D;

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
        if (clip is not TimelineAnimationOverrideClip overrideClip)
            throw new ArgumentException(
                "AnimationOverrideBinder requires a TimelineAnimationOverrideClip.",
                nameof(clip));
        Apply(entity, overrideClip.Curve.Sample(localTime), overrideClip.ParameterName);
    }

    /// <inheritdoc/>
    public void Apply(EntityRef entity, float value)
    {
        throw new InvalidOperationException(
            "Animation override tracks require Evaluate with a TimelineAnimationOverrideClip parameter name.");
    }

    private static void Apply(EntityRef entity, float value, string parameterName)
    {
        if (entity.Inner.Bits == 0)
            throw new InvalidOperationException("Timeline animation override target is empty.");

        var animator = new Node(entity.Inner).Get<Animator3D>();
        if (animator is null)
            throw new InvalidOperationException(
                "Timeline animation override target does not have an Animator3D component.");

        animator.SetFloatByName(parameterName, value);
    }

    /// <inheritdoc/>
    public void OnClipEnter(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip)
            throw new ArgumentException(
                "AnimationOverrideBinder requires a TimelineAnimationOverrideClip.",
                nameof(clip));
        if (entity.Inner.Bits == 0)
        {
            overrideClip.Snapshot = null;
            throw new InvalidOperationException("Timeline animation override target is empty.");
        }

        var animator = new Node(entity.Inner).Get<Animator3D>();
        if (animator is null)
        {
            overrideClip.Snapshot = null;
            throw new InvalidOperationException(
                "Timeline animation override target does not have an Animator3D component.");
        }

        overrideClip.Snapshot = animator.GetFloatByName(overrideClip.ParameterName);
    }

    /// <inheritdoc/>
    public void OnClipExit(EntityRef entity, TimelineClip clip)
    {
        if (clip is not TimelineAnimationOverrideClip overrideClip)
            throw new ArgumentException(
                "AnimationOverrideBinder requires a TimelineAnimationOverrideClip.",
                nameof(clip));
        if (overrideClip.Snapshot is not float snapshotValue) return;

        try
        {
            if (entity.Inner.Bits == 0)
                throw new InvalidOperationException("Timeline animation override target is empty.");

            var animator = new Node(entity.Inner).Get<Animator3D>();
            if (animator is null)
                throw new InvalidOperationException(
                    "Timeline animation override target does not have an Animator3D component.");

            animator.SetFloatByName(overrideClip.ParameterName, snapshotValue);
        }
        finally
        {
            overrideClip.Snapshot = null;
        }
    }
}
