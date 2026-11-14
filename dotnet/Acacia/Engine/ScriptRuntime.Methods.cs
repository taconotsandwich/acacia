namespace Acacia.Engine;

/// <summary>
/// How a script type name matched a method table. The values are the native
/// <c>ScriptMethodMatch</c> values, so the timeline binder compares both languages directly.
/// </summary>
internal enum ScriptMethodMatch : uint
{
    None = 0,
    FullName = 1,
    SimpleName = 2,

    /// <summary>More than one script type owns the simple name; only their full names resolve.</summary>
    SharedSimpleName = 3,
}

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

    /// <summary>
    /// Match <paramref name="typeName"/> against the full names, then the simple names.
    /// <paramref name="table"/> is set for <see cref="ScriptMethodMatch.FullName"/> and
    /// <see cref="ScriptMethodMatch.SimpleName"/> only.
    /// </summary>
    internal static ScriptMethodMatch MatchScriptMethods(string typeName, out ScriptMethodTable? table)
    {
        if (s_methodTablesByFullName.TryGetValue(typeName, out table))
            return ScriptMethodMatch.FullName;
        if (!s_methodTablesBySimpleName.TryGetValue(typeName, out table))
            return ScriptMethodMatch.None;
        return table is null ? ScriptMethodMatch.SharedSimpleName : ScriptMethodMatch.SimpleName;
    }

    /// <summary>The table registered under a full name, else under an unshared simple name.</summary>
    internal static ScriptMethodTable? FindScriptMethods(string typeName)
    {
        MatchScriptMethods(typeName, out ScriptMethodTable? table);
        return table;
    }

    private static void ClearScriptMethods()
    {
        s_methodTablesByFullName.Clear();
        s_methodTablesBySimpleName.Clear();
    }
}
