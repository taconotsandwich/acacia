#nullable enable

namespace Acacia.Engine.Animation3D;

public readonly record struct AnimationTag(string Name)
{
    public static AnimationTag From(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return new AnimationTag(name);
    }
}
