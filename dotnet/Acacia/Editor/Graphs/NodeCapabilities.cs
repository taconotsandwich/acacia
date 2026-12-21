namespace Acacia.Editor.Graphs;

[Flags]
public enum NodeCapabilities : uint
{
    Selectable = 1u << 0,
    Movable = 1u << 1,
    Deletable = 1u << 2,
    Copyable = 1u << 3,
    Duplicable = 1u << 4,
    Resizable = 1u << 5,
    Groupable = 1u << 6,
    Collapsible = 1u << 7,
    Renamable = 1u << 8,
}
