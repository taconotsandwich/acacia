using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>A generated tree read: fills <paramref name="value"/> from <paramref name="table"/>.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void TreeRead<T>(ref T value, Dictionary<string, object> table, TreeReader reader);
