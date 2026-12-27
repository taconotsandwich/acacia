#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// A 2D animation graph authored in the editor and loaded through the AssetServer.
/// Scripts name its parameters here (<c>graph.Float("speed")</c>) and pass the typed
/// handles to <see cref="Animator2D"/>.
/// </summary>
[AssetCatalogType("acacia.animation2d.animationgraph")]
public sealed class AnimationGraph2DAsset : Asset
{
    internal AnimationGraph2DAsset(AssetId id) => Id = id;

    /// <summary>The graph's float parameter named <paramref name="name"/>.</summary>
    public AnimationFloat Float(string name) => new(default, RequireName(name));

    /// <summary>The graph's bool parameter named <paramref name="name"/>.</summary>
    public AnimationBool Bool(string name) => new(default, RequireName(name));

    /// <summary>The graph's int parameter named <paramref name="name"/>.</summary>
    public AnimationInt Int(string name) => new(default, RequireName(name));

    /// <summary>The graph's trigger parameter named <paramref name="name"/>.</summary>
    public AnimationTrigger Trigger(string name) => new(default, RequireName(name));

    private static string RequireName(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return name;
    }
}
