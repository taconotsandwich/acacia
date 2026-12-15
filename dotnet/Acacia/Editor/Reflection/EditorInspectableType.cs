using Acacia.Editor.Inspection;
using Acacia.Engine;

namespace Acacia.Editor.Reflection;

public sealed record EditorInspectableType(
    Type Type,
    EditorInspectableTypeKind Kind,
    string StableId,
    string DisplayName
);
