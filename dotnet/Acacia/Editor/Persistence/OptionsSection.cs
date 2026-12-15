using Acacia.Engine.Persistence;

namespace Acacia.Editor.Persistence;

public sealed record OptionsSection(
    PersistenceTypeSchema Schema,
    bool IsRegistered);
