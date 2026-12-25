#nullable enable

namespace Acacia.Engine.Animation;

public readonly record struct AnimationSlotId(uint Value)
{
    public bool IsEmpty => Value == 0;
}
