using System.Text.Json.Serialization;

namespace Acacia.Editor;

internal sealed record ShortcutDeclaration(
    string CommandId,
    string Shortcut,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Context
);
