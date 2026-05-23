namespace Acacia.Engine.Timeline;

/// <summary>
/// Built-in binder that overrides an <c>Animator</c> float parameter for the duration of a
/// clip. Implementation lands alongside <c>TimelineAnimationOverrideClip</c>; this stub
/// exists so the generated <c>GeneratedTrackBinders.Register</c> call resolves at compile
/// time while the binder body is iterated on.
/// </summary>
/// <remarks>
/// Spec: the design notes section 4.4. Hand-written rather than generated because the
/// snapshot/restore lifecycle has no per-track variability.
/// </remarks>
public sealed class AnimationOverrideBinder : ITrackBinder<float>
{
    /// <inheritdoc/>
    public void Evaluate(EntityRef entity, TimelineClip clip, float localTime, float normalizedTime)
    {
        // TODO(timeline): sample TimelineCurveClip<float>.Curve at localTime, forward to Apply.
    }

    /// <inheritdoc/>
    public void Apply(EntityRef entity, float value)
    {
        // TODO(timeline): Animator.SetFloat with snapshot/restore semantics on clip enter/exit.
    }
}
