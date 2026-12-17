using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed record PersistenceTypeSchema(
    string Name,
    string DisplayName,
    ulong? OptionsTypeId,
    IReadOnlyList<PersistenceFieldSchema> Fields
);
