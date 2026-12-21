namespace Acacia.Editor.Graphs;

/// <summary>Declares a <see cref="GraphLiveAdapter"/> for a graph domain.</summary>
[AttributeUsage(AttributeTargets.Class, Inherited = false, AllowMultiple = false)]
public sealed class GraphLiveAdapterAttribute : Attribute
{
    public GraphLiveAdapterAttribute(string domain)
    {
        Domain = domain;
    }

    public string Domain { get; }
}
