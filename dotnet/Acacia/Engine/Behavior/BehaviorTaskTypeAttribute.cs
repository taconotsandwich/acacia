#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// Declares a class deriving from <see cref="BehaviorTask"/> as a task type any graph can use. The
/// <c>LeafBindingGenerator</c> registers it under <see cref="Id"/> and describes it, with its
/// configuration fields, in the assembly's behavior task manifest.
/// </summary>
/// <remarks>
/// A task with configuration derives from <see cref="BehaviorTask{TConfig}"/>, where the configuration
/// is a <c>readonly record struct</c>: each constructor parameter is a field, required unless it has a
/// default. A field is a <c>bool</c>, <c>int</c>, <c>float</c>, <c>string</c>, enum,
/// <see cref="AssetRef{T}"/>, or typed identifier (a <c>readonly record struct</c> over one <c>uint</c>).
/// </remarks>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no behavior task attribute.")]
public sealed class BehaviorTaskTypeAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorTaskTypeAttribute"/> class.</summary>
    /// <param name="id">
    /// The stable identifier graphs reference this task type by. Identifiers that start with
    /// <c>acacia.</c> are reserved for the engine's own tasks.
    /// </param>
    public BehaviorTaskTypeAttribute(string id)
    {
        BehaviorGuards.RequireName(id, nameof(id));
        Id = id;
    }

    /// <summary>Gets the stable identifier graphs reference this task type by.</summary>
    public string Id { get; }

    /// <summary>Gets or sets an optional editor-palette category for this task type.</summary>
    public string? Category { get; set; }

    /// <summary>Gets or sets an optional tooltip describing this task type for the editor palette.</summary>
    public string? Tooltip { get; set; }
}
