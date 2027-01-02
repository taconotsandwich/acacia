namespace Acacia.Engine.Animation;

/// <summary>Why an animator was not bound to a graph.</summary>
public enum GraphInstanceError : byte
{
    /// <summary>The node is dead or carries no animator.</summary>
    MissingAnimator = 0,

    /// <summary>The graph reference is empty.</summary>
    EmptyGraph = 1,

    /// <summary>The graph is not in the asset catalog, or the catalog files it under another type.</summary>
    UnresolvedGraph = 2,
}
