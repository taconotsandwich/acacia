#nullable enable
using System.Collections.ObjectModel;

namespace Acacia.Engine.Animation3D;

internal sealed class AnimationGraphDescriptor
{
    internal AnimationGraphDescriptor(
        string name,
        AssetRef<SkeletonAsset> skeleton,
        IReadOnlyList<AnimationParameterDescriptor> parameters,
        IReadOnlyList<AnimationSlot> slots,
        IReadOnlyList<AnimationNodeDescriptor> nodes,
        AnimationNodeId output
    )
    {
        Name = name;
        SkeletonId = skeleton;
        Parameters = new ReadOnlyCollection<AnimationParameterDescriptor>(parameters.ToArray());
        Slots = new ReadOnlyCollection<AnimationSlot>(slots.ToArray());
        Nodes = new ReadOnlyCollection<AnimationNodeDescriptor>(nodes.ToArray());
        Output = output;
    }

    public string Name { get; }
    public AssetRef<SkeletonAsset> SkeletonId { get; }
    public IReadOnlyList<AnimationParameterDescriptor> Parameters { get; }
    public IReadOnlyList<AnimationSlot> Slots { get; }
    public IReadOnlyList<AnimationNodeDescriptor> Nodes { get; }
    public AnimationNodeId Output { get; }
}
