
#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>The kind of a behavior-graph leaf, mirroring the three <see cref="LeafTable"/> registries.</summary>
public enum LeafKind
{
    /// <summary>A <c>bool Method()</c> predicate registered via <see cref="LeafTable.Condition"/>.</summary>
    Condition,

    /// <summary>A <c>LayerStatus Method()</c> delegate registered via <see cref="LeafTable.Task"/>.</summary>
    Task,

    /// <summary>A <c>void Method()</c> delegate registered via <see cref="LeafTable.Action"/>.</summary>
    Action,
}

/// <summary>Identifies a leaf required by a behavior graph by both name and kind.</summary>
/// <param name="Name">The registered leaf name.</param>
/// <param name="Kind">The leaf kind the graph expects for <paramref name="Name"/>.</param>
/// <param name="Config">The typed configuration a task-type node carries; <see langword="null"/> for a method leaf.</param>
public readonly record struct LeafRequirement(string Name, LeafKind Kind, BehaviorTaskConfig? Config = null);

/// <summary>
/// A design-time description of a single behavior-graph leaf. The <c>LeafBindingGenerator</c>
/// emits one entry per attributed method into a per-class <c>LeafCatalog</c>, feeding the editor
/// palette and the Phase-3 descriptor validator without any reflection.
/// </summary>
public readonly struct LeafCatalogEntry
{
    /// <summary>Initializes a new instance of the <see cref="LeafCatalogEntry"/> struct.</summary>
    /// <param name="name">The registered leaf name (attribute override or method name).</param>
    /// <param name="kind">The leaf kind.</param>
    /// <param name="signature">The leaf's C# signature, e.g. <c>bool IsHungry()</c>.</param>
    /// <param name="category">The optional editor-palette category.</param>
    /// <param name="tooltip">The optional editor tooltip.</param>
    public LeafCatalogEntry(string name, LeafKind kind, string signature, string? category, string? tooltip)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireLeafKind(kind, nameof(kind));
        BehaviorGuards.RequireName(signature, nameof(signature));
        Name = name;
        Kind = kind;
        Signature = signature;
        Category = category;
        Tooltip = tooltip;
    }

    /// <summary>Gets the registered leaf name (attribute <c>Name</c> override or the method name).</summary>
    public string Name { get; }

    /// <summary>Gets the leaf kind.</summary>
    public LeafKind Kind { get; }

    /// <summary>Gets the leaf's C# signature, e.g. <c>bool IsHungry()</c>.</summary>
    public string Signature { get; }

    /// <summary>Gets the optional editor-palette category, or <see langword="null"/>.</summary>
    public string? Category { get; }

    /// <summary>Gets the optional editor tooltip, or <see langword="null"/>.</summary>
    public string? Tooltip { get; }
}
