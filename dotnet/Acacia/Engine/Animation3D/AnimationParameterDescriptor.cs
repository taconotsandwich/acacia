#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationParameterDescriptor(
    AnimationParameterId Id,
    string Name,
    AnimationParameterKind Kind,
    object? DefaultValue
);
