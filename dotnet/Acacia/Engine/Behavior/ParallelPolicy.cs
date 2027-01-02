#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Determines when a <c>Parallel</c> behavior-tree node resolves.</summary>
public enum ParallelPolicy : byte
{
    /// <summary>Succeeds when any child succeeds; fails only when every child fails.</summary>
    RequireOne,

    /// <summary>Succeeds when every child succeeds; fails as soon as any child fails.</summary>
    RequireAll,
}
