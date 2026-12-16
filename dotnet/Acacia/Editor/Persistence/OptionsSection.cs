using Acacia.Engine.CompilerServices;

namespace Acacia.Editor.Persistence;

public sealed record OptionsSection(PersistenceTypeSchema Schema, bool IsRegistered);
