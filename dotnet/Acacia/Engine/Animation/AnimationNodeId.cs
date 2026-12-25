#nullable enable

namespace Acacia.Engine.Animation;

public readonly record struct AnimationNodeId(uint Value)
{
    public bool IsEmpty => Value == 0;
}
