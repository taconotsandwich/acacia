#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>
/// A bool parameter of an animation graph, as <see cref="AnimationGraph3DAsset.Bool"/> names it.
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
