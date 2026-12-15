#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationMirrorNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    AssetRef<MirrorMappingAsset> MirrorMap
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Mirror);
