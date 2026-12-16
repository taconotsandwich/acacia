namespace Acacia.Engine.Persistence;

public sealed record PersistenceTypeSchema(
    string Name,
    string DisplayName,
    ulong? OptionsTypeId,
    IReadOnlyList<PersistenceFieldSchema> Fields
);
