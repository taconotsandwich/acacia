namespace Acacia.Engine.Persistence;

public enum PersistenceFieldKind
{
    Bool,
    Int32,
    Int64,
    Float32,
    Float64,
    String,
    Enum,
    Object,
    Array,
    List,
}

public sealed record PersistenceFieldSchema(
    string Name,
    string StorageName,
    PersistenceFieldKind Kind,
    string TypeName,
    PersistenceFieldSchema? Element,
    IReadOnlyList<PersistenceFieldSchema> Fields,
    IReadOnlyList<string> Options);

public sealed record PersistenceTypeSchema(
    string Name,
    string DisplayName,
    uint? OptionsTypeId,
    IReadOnlyList<PersistenceFieldSchema> Fields);
