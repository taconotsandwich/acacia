#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Behavior;

/// <summary>Provides data for the <see cref="AgentBrain.OnGraphChanged"/> event.</summary>
public sealed class GraphChangedEventArgs : EventArgs
{
    /// <summary>Initializes a new instance of the <see cref="GraphChangedEventArgs"/> class.</summary>
    /// <param name="previousAsset">The graph asset that was previously active, or <see langword="null"/>.</param>
    /// <param name="newAsset">The graph asset now driving the brain.</param>
    public GraphChangedEventArgs(BehaviorGraphAsset? previousAsset, BehaviorGraphAsset newAsset)
    {
        ArgumentNullException.ThrowIfNull(newAsset);
        PreviousAsset = previousAsset;
        NewAsset = newAsset;
    }

    /// <summary>Gets the graph asset that was previously active, or <see langword="null"/>.</summary>
    public BehaviorGraphAsset? PreviousAsset { get; }

    /// <summary>Gets the graph asset now driving the brain.</summary>
    public BehaviorGraphAsset NewAsset { get; }
}
