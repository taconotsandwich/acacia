#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal abstract record AnimationNodeDescriptor(AnimationNodeId Id, AnimationNodeKind Kind);
