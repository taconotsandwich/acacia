namespace Acacia.Engine;

/// <summary>Makes a script's node the one a viewport click selects first.</summary>
/// <remarks>
/// A click in the editor viewport on a node under this script's node selects
/// this node; a second click selects the node clicked. With several marked
/// nodes above the one clicked, the nearest is selected.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
[NoRustTwin("Rust spells this as the selection_base argument of the script attribute.")]
public sealed class SelectionBaseAttribute : Attribute { }
