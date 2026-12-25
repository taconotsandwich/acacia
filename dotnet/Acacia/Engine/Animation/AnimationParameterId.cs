#nullable enable

namespace Acacia.Engine.Animation;

public readonly record struct AnimationParameterId(uint Value)
{
    public bool IsEmpty => Value == 0;
}
