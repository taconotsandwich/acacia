#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>
/// A float parameter of an animation graph, as <see cref="AnimationGraph3DAsset.Float"/> names it.
/// </summary>
public readonly record struct AnimationFloat
{
    internal AnimationFloat(AnimationParameterId id, string name)
    {
        Id = id;
        Name = name;
    }

    /// <summary>The parameter's name in the graph.</summary>
    public string Name { get; }

    internal AnimationParameterId Id { get; }
}
