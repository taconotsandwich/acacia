#nullable enable

using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>The kind of a behavior-graph leaf, mirroring the three <see cref="LeafTable"/> registries.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public enum LeafKind
{
    /// <summary>A <c>bool Method()</c> predicate registered via <see cref="LeafTable.Condition"/>.</summary>
    Condition,

    /// <summary>A <c>LayerStatus Method()</c> delegate registered via <see cref="LeafTable.Task"/>.</summary>
    Task,

    /// <summary>A <c>void Method()</c> delegate registered via <see cref="LeafTable.Action"/>.</summary>
    Action,
}
