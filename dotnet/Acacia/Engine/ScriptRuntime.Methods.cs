namespace Acacia.Engine;

/// <summary>
/// The methods a script type lets a timeline method-call clip fire: its parameterless void
/// methods, by name, as the source generator listed them.
/// </summary>
internal abstract class ScriptMethodTable(string fullName)
{
    internal string FullName { get; } = fullName;

    internal abstract bool HasMethod(string method);

    /// <summary>The node's script of this exact type, or null when it has none.</summary>
    internal abstract AcaciaScript? Find(Node node);

    internal abstract void Invoke(AcaciaScript script, string method);
}

public static partial class ScriptRuntime
{
    private static readonly Dictionary<string, ScriptMethodTable> s_methodTablesByFullName =
        new(StringComparer.Ordinal);

    // A null value marks a simple name two script types share; only their full names resolve.
    private static readonly Dictionary<string, ScriptMethodTable?> s_methodTablesBySimpleName =
        new(StringComparer.Ordinal);

    private sealed class ScriptMethodTable<T>(string fullName, Func<string, Action<T>?> methods)
        : ScriptMethodTable(fullName)
        where T : AcaciaScript
    {
        internal override bool HasMethod(string method) => methods(method) is not null;

        internal override AcaciaScript? Find(Node node) => node.Get<T>();

        internal override void Invoke(AcaciaScript script, string method)
        {
            Action<T> call = methods(method)
                ?? throw new InvalidOperationException($"Script '{FullName}' has no method '{method}'.");
            call((T)script);
        }
    }

    public static void RegisterScriptMethods<T>(string name, string fullName, Func<string, Action<T>?> methods)
        where T : AcaciaScript
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentException.ThrowIfNullOrWhiteSpace(fullName);
        ArgumentNullException.ThrowIfNull(methods);

        var table = new ScriptMethodTable<T>(fullName, methods);
        s_methodTablesByFullName[fullName] = table;
        s_methodTablesBySimpleName[name] =
            s_methodTablesBySimpleName.TryGetValue(name, out ScriptMethodTable? existing) &&
            existing?.FullName != fullName
                ? null
                : table;
    }

    /// <summary>The table registered under a full name, else under an unshared simple name.</summary>
    internal static ScriptMethodTable? FindScriptMethods(string typeName) =>
        s_methodTablesByFullName.TryGetValue(typeName, out ScriptMethodTable? table)
            ? table
            : s_methodTablesBySimpleName.GetValueOrDefault(typeName);

    private static void ClearScriptMethods()
    {
        s_methodTablesByFullName.Clear();
        s_methodTablesBySimpleName.Clear();
    }
}
