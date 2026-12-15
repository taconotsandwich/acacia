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
