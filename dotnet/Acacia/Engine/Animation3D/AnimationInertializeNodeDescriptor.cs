#nullable enable
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

public sealed record AnimationInertializeNodeDescriptor(AnimationNodeId Id, AnimationNodeId Input, float Duration)
    : AnimationNodeDescriptor(Id, AnimationNodeKind.Inertialize);
