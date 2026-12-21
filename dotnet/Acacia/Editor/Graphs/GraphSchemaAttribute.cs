namespace Acacia.Editor.Graphs;

/// <summary>Declares a <see cref="GraphSchemaProvider"/> for a graph domain.</summary>
[AttributeUsage(AttributeTargets.Class, Inherited = false, AllowMultiple = false)]
public sealed class GraphSchemaAttribute : Attribute
{
    public GraphSchemaAttribute(string domain)
    {
        Domain = domain;
    }

    public string Domain { get; }
}
