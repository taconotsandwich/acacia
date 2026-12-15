#nullable enable

namespace Acacia.Engine.Behavior;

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
