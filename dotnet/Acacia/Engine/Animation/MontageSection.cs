#nullable enable

namespace Acacia.Engine.Animation;

public readonly record struct MontageSection(string Name)
{
    public static MontageSection From(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return new MontageSection(name);
    }
}
