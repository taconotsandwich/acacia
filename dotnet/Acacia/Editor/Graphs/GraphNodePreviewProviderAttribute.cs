namespace Acacia.Editor.Graphs;

/// <summary>Declares a <see cref="GraphNodePreviewProvider"/> for a graph domain.</summary>
[AttributeUsage(AttributeTargets.Class, Inherited = false, AllowMultiple = false)]
public sealed class GraphNodePreviewProviderAttribute : Attribute
{
    public GraphNodePreviewProviderAttribute(string domain)
    {
        Domain = domain;
    }

    public string Domain { get; }
}
