using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Graphs;

public sealed record GraphTypeDescriptor
{
    public string Reference { get; init; } = string.Empty;

    public string DisplayName { get; init; } = string.Empty;

    public Color? Color { get; init; }

    public string? VariableType { get; init; }
}
