using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>A generated tree write: the table of <paramref name="value"/>'s fields.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public delegate Dictionary<string, object> TreeWrite<in T>(T value, TreeWriter writer);
