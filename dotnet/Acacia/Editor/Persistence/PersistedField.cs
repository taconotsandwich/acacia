namespace Acacia.Editor.Persistence;

/// <summary>A stored field of a save or options type: its key and its C# type.</summary>
public sealed record PersistedField(string Name, string TypeName);
