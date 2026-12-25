#nullable enable

namespace Acacia.Engine.Animation3D;

/// <summary>
/// A trigger parameter of an animation graph, as <see cref="AnimationGraph3DAsset.Trigger"/> names it.
/// </summary>
public readonly record struct AnimationTrigger
{
    internal AnimationTrigger(AnimationParameterId id, string name)
    {
        Id = id;
        Name = name;
    }

    /// <summary>The parameter's name in the graph.</summary>
    public string Name { get; }

    internal AnimationParameterId Id { get; }
}
