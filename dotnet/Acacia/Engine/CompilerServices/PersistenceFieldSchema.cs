using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>A stored field of a save or options type: its key and its C# type.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed record PersistenceFieldSchema(string Name, string TypeName);
