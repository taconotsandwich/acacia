using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>A stored field of a save or options type: its key and its C# type.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed record PersistenceFieldSchema(string Name, string TypeName);
