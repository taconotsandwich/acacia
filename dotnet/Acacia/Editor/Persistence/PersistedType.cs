using Acacia.Engine.CompilerServices;

namespace Acacia.Editor.Persistence;

/// <summary>A save or options type of the loaded scripts, as the browsers list it.</summary>
public sealed record PersistedType(string Name, string DisplayName, IReadOnlyList<PersistedField> Fields)
{
    internal static PersistedType From(PersistenceTypeSchema schema) =>
        new(
            schema.Name,
            schema.DisplayName,
            schema.Fields.Select(static field => new PersistedField(field.Name, field.TypeName)).ToArray()
        );
}
