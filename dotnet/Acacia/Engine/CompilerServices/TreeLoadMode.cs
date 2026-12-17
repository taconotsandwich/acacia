using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>How a value-tree read treats data that does not fit the C# type.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public enum TreeLoadMode
{
    /// <summary>
    /// An unknown key, a wrong value type, an unknown enum name or an unknown <c>[Reference]</c> type is an error
    /// naming its path.
    /// </summary>
    Strict,

    /// <summary>
    /// An unknown key is dropped, a field with a bad value keeps its value, and an unknown <c>[Reference]</c> type
    /// reads as null.
    /// </summary>
    Lenient,
}
