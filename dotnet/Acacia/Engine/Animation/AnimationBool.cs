#nullable enable

namespace Acacia.Engine.Animation;

/// <summary>
/// A bool parameter of an animation graph.
/// </summary>
public readonly record struct AnimationBool
{
    internal AnimationBool(AnimationParameterId id, string name)
    {
        Id = id;
        Name = name;
    }

    /// <summary>The parameter's name in the graph.</summary>
    public string Name { get; }

    internal AnimationParameterId Id { get; }
}
