#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationStateDescriptor(string Name, AnimationNodeId Pose, IReadOnlyList<string> Tags);
