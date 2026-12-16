#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationParameterDescriptor(
    AnimationParameterId Id,
    string Name,
    AnimationParameterKind Kind,
    object? DefaultValue
);
