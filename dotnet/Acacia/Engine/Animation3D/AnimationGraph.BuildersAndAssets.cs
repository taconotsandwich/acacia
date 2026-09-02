#nullable enable
using System.Collections.ObjectModel;
using System.Text;
using System.Numerics;

namespace Acacia.Engine.Animation3D;

public sealed class AnimationBlendSpace1DBuilder
{
    private readonly AnimationGraph _graph;
    private readonly AnimationFloat _parameter;
    private readonly List<AnimationBlendSpace1DEntry> _entries = new();
    private AnimationPose? _built;

    internal AnimationBlendSpace1DBuilder(AnimationGraph graph, AnimationFloat parameter)
    {
        _graph = graph;
        _parameter = parameter;
    }

    public AnimationBlendSpace1DBuilder Entry(float position, AssetRef<AnimationClip3DAsset> clip)
    {
        EnsureNotBuilt();
        AnimationGraph.RequireFinite(position, nameof(position));
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        _entries.Add(new AnimationBlendSpace1DEntry(position, clip));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddBlendSpace1D(_parameter, _entries);

    public static implicit operator AnimationPose(AnimationBlendSpace1DBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("BlendSpace1D has already been built.");
    }
}

public sealed class AnimationBlendSpace2DBuilder
{
    private readonly AnimationGraph _graph;
    private readonly AnimationFloat _x;
    private readonly AnimationFloat _y;
    private readonly List<AnimationBlendSpace2DEntry> _entries = new();
    private AnimationPose? _built;

    internal AnimationBlendSpace2DBuilder(AnimationGraph graph, AnimationFloat x, AnimationFloat y)
    {
        _graph = graph;
        _x = x;
        _y = y;
    }

    public AnimationBlendSpace2DBuilder Entry(Vector2 position, AssetRef<AnimationClip3DAsset> clip)
    {
        EnsureNotBuilt();
        AnimationGraph.RequireFinite(position, nameof(position));
        if (clip.IsEmpty)
            throw new ArgumentException("Clip reference must not be empty.", nameof(clip));
        _entries.Add(new AnimationBlendSpace2DEntry(position, clip));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddBlendSpace2D(_x, _y, _entries);

    public static implicit operator AnimationPose(AnimationBlendSpace2DBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("BlendSpace2D has already been built.");
    }
}

public sealed class AnimationStateMachineBuilder
{
    public const string AnyState = "Any";

    private readonly AnimationGraph _graph;
    private readonly List<AnimationStateDescriptor> _states = new();
    private readonly List<AnimationTransitionDescriptor> _transitions = new();
    private AnimationPose? _built;

    internal AnimationStateMachineBuilder(AnimationGraph graph) => _graph = graph;

    public AnimationStateMachineBuilder State(string name, AnimationPose pose, params string[] tags)
    {
        EnsureNotBuilt();
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        if (string.Equals(name, AnyState, StringComparison.Ordinal))
            throw new ArgumentException($"'{AnyState}' is reserved for any-state transitions.", nameof(name));
        if (pose.Id.IsEmpty)
            throw new ArgumentException("Animation pose handle is empty.", nameof(pose));
        if (_states.Any(state => state.Name == name))
            throw new InvalidOperationException($"Animation state '{name}' already exists.");
        ArgumentNullException.ThrowIfNull(tags);
        foreach (var tag in tags)
            ArgumentException.ThrowIfNullOrWhiteSpace(tag);
        _states.Add(new AnimationStateDescriptor(name, pose.Id, tags.ToArray()));
        return this;
    }

    public AnimationStateMachineBuilder Transition(
        string source,
        string target,
        AnimationCondition condition,
        float duration = 0.15f,
        short priority = 0,
        bool interruptible = true)
    {
        EnsureNotBuilt();
        ArgumentException.ThrowIfNullOrWhiteSpace(source);
        ArgumentException.ThrowIfNullOrWhiteSpace(target);
        if (condition.IsEmpty)
            throw new ArgumentException("Animation transition condition is empty.", nameof(condition));
        AnimationGraph.RequireNonNegative(duration, nameof(duration));
        _transitions.Add(new AnimationTransitionDescriptor(
            source,
            target,
            condition.Descriptor,
            duration,
            priority,
            interruptible));
        return this;
    }

    public AnimationPose Build() => _built ??= _graph.AddStateMachine(_states, _transitions);

    public static implicit operator AnimationPose(AnimationStateMachineBuilder builder) => builder.Build();

    private void EnsureNotBuilt()
    {
        if (_built.HasValue)
            throw new InvalidOperationException("StateMachine has already been built.");
    }
}

[AssetCatalogType("acacia.animation3d.animationgraph")]
public sealed class AnimationGraphAsset : Asset
{
    public AnimationGraphDescriptor? Descriptor { get; set; }

    public byte[] ToRuntimeBytes()
    {
        if (Descriptor == null)
            throw new InvalidOperationException("Animation graph asset has no descriptor.");
        return AnimationGraphBinary.Write(Descriptor);
    }
}

[AssetCatalogType("acacia.animation3d.skeleton")]
public sealed class SkeletonAsset : Asset;

[AssetCatalogType("acacia.animation3d.bonemask")]
public sealed class BoneMaskAsset : Asset;

[AssetCatalogType("acacia.animation3d.mirrormapping")]
public sealed class MirrorMappingAsset : Asset;

[AssetCatalogType("acacia.animation3d.motiondatabase")]
public sealed class MotionDatabaseAsset : Asset;

/// <summary>Morph target data loaded through the AssetServer.</summary>
[AssetCatalogType("acacia.animation3d.morphtargetdata")]
public sealed class MorphTargetDataAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal MorphTargetDataAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}

[AssetCatalogType("acacia.animation3d.parameterlayout")]
public sealed class ParameterLayoutAsset : Asset;

[AssetCatalogType("acacia.animation3d.skin")]
public sealed class SkinAsset : Asset;
