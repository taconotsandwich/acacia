#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationMirrorNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    AssetRef<MirrorMappingAsset> MirrorMap
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Mirror);
