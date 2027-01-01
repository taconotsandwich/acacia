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
    private readonly AssetServerAssetState _state;

    internal AnimationGraph3DAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    /// <summary>The graph's float parameter named <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">The graph declares no such parameter.</exception>
    public AnimationFloat Float(string name) => new(default, Require(name, AnimationParameterKind.Float));

    /// <summary>The graph's bool parameter named <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">The graph declares no such parameter.</exception>
    public AnimationBool Bool(string name) => new(default, Require(name, AnimationParameterKind.Bool));

    /// <summary>The graph's int parameter named <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">The graph declares no such parameter.</exception>
    public AnimationInt Int(string name) => new(default, Require(name, AnimationParameterKind.Int));

    /// <summary>The graph's trigger parameter named <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">The graph declares no such parameter.</exception>
    public AnimationTrigger Trigger(string name) => new(default, Require(name, AnimationParameterKind.Trigger));

    /// <summary>The graph's three-component vector parameter named <paramref name="name"/>.</summary>
    /// <exception cref="ArgumentException">The graph declares no such parameter.</exception>
    public AnimationVector3 Vector3(string name) => new(default, Require(name, AnimationParameterKind.Vector3));

    private unsafe string Require(string name, AnimationParameterKind kind) =>
        AnimationGraphParameters.Require(
            _state.Handle,
            name,
            kind,
            &NativeMethods.acacia_animation_graph3d_parameter_kind
        );
}
