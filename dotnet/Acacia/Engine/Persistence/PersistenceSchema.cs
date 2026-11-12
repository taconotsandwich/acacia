namespace Acacia.Engine.Persistence;

/// <summary>A stored field of a save or options type: its key and its C# type.</summary>
public sealed record PersistenceFieldSchema(string Name, string TypeName);

public sealed record PersistenceTypeSchema(
    string Name,
    string DisplayName,
    ulong? OptionsTypeId,
    IReadOnlyList<PersistenceFieldSchema> Fields);
