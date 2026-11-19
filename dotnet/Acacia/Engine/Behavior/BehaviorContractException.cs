#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Identifies why a graph's leaf could not be bound.</summary>
public enum BehaviorBindingProblemKind
{
    /// <summary>A condition, task, or action method the graph names is not defined by the owner.</summary>
    MissingLeaf,

    /// <summary>A typed task node names a task type no package registered.</summary>
    MissingTaskType,

    /// <summary>A required configuration field has no value.</summary>
    MissingRequiredValue,

    /// <summary>A configuration value does not have the field's kind, or names no member of its enum.</summary>
    IncompatibleValue,

    /// <summary>A configuration value names a field the task type does not declare.</summary>
    UnknownField,

    /// <summary>A configuration value references an asset that does not resolve to the field's type.</summary>
    UnresolvedAsset,
}

/// <summary>One reason a graph cannot bind, reported before the graph runs.</summary>
public sealed class BehaviorBindingProblem
{
    internal BehaviorBindingProblem(
        BehaviorBindingProblemKind kind,
        LeafRequirement leaf,
        string? field,
        string message)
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

/// <summary>
/// Thrown when a <see cref="BehaviorGraphAsset"/> cannot bind to its owner: a method leaf is missing,
/// or a typed task node names an unregistered type or carries invalid configuration. The exception
/// message names every problem.
/// </summary>
public sealed class BehaviorContractException : InvalidOperationException
{
    internal BehaviorContractException(
        Type brainType,
        BehaviorGraphAsset asset,
        IReadOnlyList<BehaviorBindingProblem> problems)
        : base(BuildMessage(brainType, asset, problems))
    {
        BrainType = brainType;
        Asset = asset;
        Problems = problems.ToArray();
        MissingLeaves = problems
            .Where(static problem => problem.Kind == BehaviorBindingProblemKind.MissingLeaf)
            .Select(static problem => problem.Leaf)
            .ToArray();
    }

    /// <summary>Gets the owner type the graph was bound to.</summary>
    public Type BrainType { get; }

    /// <summary>Gets the offending graph asset.</summary>
    public BehaviorGraphAsset Asset { get; }

    /// <summary>Gets every problem found, in the graph's leaf order.</summary>
    public IReadOnlyList<BehaviorBindingProblem> Problems { get; }

    /// <summary>Gets the leaves referenced by the asset but not bound by the brain with the required kind.</summary>
    public IReadOnlyList<LeafRequirement> MissingLeaves { get; }

    private static string BuildMessage(
        Type brainType,
        BehaviorGraphAsset asset,
        IReadOnlyList<BehaviorBindingProblem> problems)
    {
        var target = asset.TargetBrain is { Length: > 0 } authored
            ? $" (authored for '{authored}')"
            : string.Empty;
        var details = string.Join(" ", problems.Select(static problem => problem.Message));
        return $"Behavior graph{target} cannot bind to brain '{brainType.FullName}'. {details}";
    }
}
