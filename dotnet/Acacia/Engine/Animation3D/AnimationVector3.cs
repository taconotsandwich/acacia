#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// A three-component vector parameter of an animation graph, as <see cref="AnimationGraph3DAsset.Vector3"/> names it.
/// </summary>
public readonly record struct AnimationVector3
{
    internal AnimationVector3(AnimationParameterId id, string name)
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
