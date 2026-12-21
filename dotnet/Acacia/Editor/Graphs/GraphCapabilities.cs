namespace Acacia.Editor.Graphs;

[Flags]
public enum GraphCapabilities : uint
{
    Variables = 1u << 0,
    Groups = 1u << 1,
    Notes = 1u << 2,
    NodeBoundaryEdges = 1u << 3,
    DynamicPorts = 1u << 4,
    SubgraphInterface = 1u << 5,
}
