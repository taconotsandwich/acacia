#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// An int parameter of an animation graph.
/// </summary>
public readonly record struct AnimationInt
{
    internal AnimationInt(AnimationParameterId id, string name)
    {
        Id = id;
        Name = name;
        Interned = AnimationParameterName.Of(name);
    }

    /// <summary>The parameter's name in the graph.</summary>
    public string Name { get; }

    internal AnimationParameterId Id { get; }

    internal AnimationParameterName? Interned { get; }
}
