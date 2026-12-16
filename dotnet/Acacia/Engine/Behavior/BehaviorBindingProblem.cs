#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>One reason a graph cannot bind, reported before the graph runs.</summary>
internal sealed class BehaviorBindingProblem
{
    internal BehaviorBindingProblem(
        BehaviorBindingProblemKind kind,
        LeafRequirement leaf,
        string? field,
        string message
    )
    {
        Kind = kind;
        Leaf = leaf;
        Field = field;
        Message = message;
    }

    /// <summary>Gets why the leaf could not be bound.</summary>
    public BehaviorBindingProblemKind Kind { get; }

    /// <summary>Gets the leaf the graph requires.</summary>
    public LeafRequirement Leaf { get; }

    /// <summary>Gets the configuration field at fault, or <see langword="null"/> for the leaf itself.</summary>
    public string? Field { get; }

    /// <summary>Gets the description of the problem.</summary>
    public string Message { get; }
}
