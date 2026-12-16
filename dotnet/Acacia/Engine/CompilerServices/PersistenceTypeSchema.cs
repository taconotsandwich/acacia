using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
public sealed record PersistenceTypeSchema(
    string Name,
    string DisplayName,
    ulong? OptionsTypeId,
    IReadOnlyList<PersistenceFieldSchema> Fields
);
