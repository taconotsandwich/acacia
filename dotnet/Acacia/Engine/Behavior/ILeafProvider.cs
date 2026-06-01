
#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// Implemented by classes that expose behavior-graph leaves (conditions, tasks, and actions). The
/// <see cref="LeafBindingGenerator"/> emits this interface and its <see cref="BindLeaves"/> body for
/// any <c>partial class</c> that declares at least one <c>[Condition]</c>, <c>[Task]</c>, or
/// <c>[Action]</c> method, binding each method as an instance-bound method-group delegate.
/// </summary>
/// <remarks>
/// This is the seam the runtime uses to populate a <see cref="LeafTable"/>: callers invoke
/// <c>((ILeafProvider)instance).BindLeaves(table)</c>. It is managed-only with no ECS dependency, so
/// leaf providers can be exercised standalone in tests.
/// </remarks>
public interface ILeafProvider
{
    /// <summary>Registers every leaf declared on this instance into <paramref name="table"/>.</summary>
    /// <param name="table">The table that receives the instance-bound leaf delegates.</param>
    void BindLeaves(LeafTable table);
}
