namespace Acacia.Engine;

/// <summary>Makes a script's node the one a viewport click selects first.</summary>
/// <remarks>
/// A click in the editor viewport on a node under this script's node selects
/// this node; a second click selects the node clicked. With several marked
/// nodes above the one clicked, the nearest is selected.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
public sealed class SelectionBaseAttribute : Attribute { }
