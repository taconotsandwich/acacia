#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// An animation graph authored in the editor and loaded through the AssetServer. Scripts never
/// build a graph; they name its parameters here, <c>graph.Float("speed")</c>, and pass the typed
/// handles to <see cref="Animator3D"/>.
/// </summary>
/// <remarks>
/// A handle carries the parameter's name and kind; the animator resolves the name in the graph it
/// runs.
/// </remarks>
[AssetCatalogType("acacia.animation3d.animationgraph")]
public sealed class AnimationGraph3DAsset : Asset
{
    internal AnimationGraph3DAsset(AssetId id) => Id = id;

    /// <summary>The graph's float parameter named <paramref name="name"/>.</summary>
    public AnimationFloat Float(string name) => new(default, RequireName(name));

    /// <summary>The graph's bool parameter named <paramref name="name"/>.</summary>
    public AnimationBool Bool(string name) => new(default, RequireName(name));

    /// <summary>The graph's int parameter named <paramref name="name"/>.</summary>
    public AnimationInt Int(string name) => new(default, RequireName(name));

    /// <summary>The graph's trigger parameter named <paramref name="name"/>.</summary>
    public AnimationTrigger Trigger(string name) => new(default, RequireName(name));

    /// <summary>The graph's three-component vector parameter named <paramref name="name"/>.</summary>
    public AnimationVector3 Vector3(string name) => new(default, RequireName(name));

    private static string RequireName(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return name;
    }
}
