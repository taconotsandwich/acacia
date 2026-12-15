#nullable enable

namespace Acacia.Engine.Animation3D;

public readonly record struct AnimationNodeId(uint Value)
{
    public bool IsEmpty => Value == 0;
}
