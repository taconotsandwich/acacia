#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// Declares on a task configuration field that a running task owns what the field's value names, so
/// that a second task claiming the same thing at the same time fails or takes it away. The editor
/// warns when two direct children of one <c>Parallel</c> do that. Nothing reads this at run time.
/// </summary>
[AttributeUsage(AttributeTargets.Parameter, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no behavior task attribute.")]
public sealed class BehaviorTaskClaimAttribute : Attribute
{
    /// <summary>Initializes a new instance of the <see cref="BehaviorTaskClaimAttribute"/> class.</summary>
    /// <param name="group">What is claimed; claims conflict only within one group.</param>
    public BehaviorTaskClaimAttribute(string group)
    {
        Group = group;
    }

    /// <summary>Gets what is claimed; claims conflict only within one group.</summary>
    public string Group { get; }

    /// <summary>Gets or sets the other fields that, with this one, say what is claimed.</summary>
    public string[]? With { get; set; }

    /// <summary>
    /// Gets or sets the enum field saying whether the task keeps its claim while it runs. Without one,
    /// it always does.
    /// </summary>
    public string? HeldWhile { get; set; }

    /// <summary>Gets or sets the member of <see cref="HeldWhile"/> under which the task keeps its claim.</summary>
    public string? HeldValue { get; set; }

    /// <summary>Gets or sets a value indicating whether an identifier of zero claims nothing.</summary>
    public bool ZeroIsFree { get; set; }
}
