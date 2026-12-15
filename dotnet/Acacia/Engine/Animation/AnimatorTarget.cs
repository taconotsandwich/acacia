#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// The animator a task drives. The default is the entity that owns the behavior graph; any other
/// value is a name bound with <see cref="AnimationTaskBlackboard.BindAnimatorTarget"/>.
/// </summary>
public readonly record struct AnimatorTarget(uint Value)
{
    /// <summary>Gets whether this means the behavior's owner.</summary>
    public bool IsOwner => Value == 0;
}
