using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>A generated tree write: the table of <paramref name="value"/>'s fields.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public delegate Dictionary<string, object> TreeWrite<in T>(T value, TreeWriter writer);
