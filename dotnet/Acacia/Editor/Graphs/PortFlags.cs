namespace Acacia.Editor.Graphs;

[Flags]
public enum PortFlags : uint
{
    Dynamic = 1u << 0,
    Optional = 1u << 1,
    Hidden = 1u << 2,
    Advanced = 1u << 3,
}
