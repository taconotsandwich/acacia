#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationStateDescriptor(string Name, AnimationNodeId Pose, IReadOnlyList<string> Tags);
