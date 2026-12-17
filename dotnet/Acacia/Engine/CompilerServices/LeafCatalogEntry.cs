#nullable enable

using System.ComponentModel;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// A design-time description of a single behavior-graph leaf. The <c>LeafBindingGenerator</c>
/// emits one entry per attributed method into a per-class <c>LeafCatalog</c>, feeding the editor
/// palette and the Phase-3 descriptor validator without any reflection.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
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
