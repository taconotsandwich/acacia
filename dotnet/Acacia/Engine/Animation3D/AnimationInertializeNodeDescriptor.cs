#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationInertializeNodeDescriptor(AnimationNodeId Id, AnimationNodeId Input, float Duration)
    : AnimationNodeDescriptor(Id, AnimationNodeKind.Inertialize);
