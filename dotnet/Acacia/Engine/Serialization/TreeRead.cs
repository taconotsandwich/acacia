namespace Acacia.Engine.Serialization;

/// <summary>A generated tree read: fills <paramref name="value"/> from <paramref name="table"/>.</summary>
public delegate void TreeRead<T>(ref T value, Dictionary<string, object> table, TreeReader reader);
