using System.Text.Json.Nodes;
using Acacia.Engine.UI;

namespace Acacia.Editor.Inspection;

/// <summary>
/// The top-level field a <see cref="FieldDrawer"/> draws: its path, the label
/// of its default row, and the descriptor key and arguments of the inspector
/// attribute drawn.
/// </summary>
internal sealed record DrawnField(string Path, string Label, string Attribute, JsonObject? Arguments)
{
    public bool Equals(DrawnField? other) =>
        other is not null
        && Path == other.Path
        && Label == other.Label
        && Attribute == other.Attribute
        && JsonNode.DeepEquals(Arguments, other.Arguments);

    public override int GetHashCode() => HashCode.Combine(Path, Label, Attribute);
}
