#nullable enable

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Behavior;

/// <summary>Identifies a leaf required by a behavior graph by both name and kind.</summary>
/// <param name="Name">The registered leaf name.</param>
/// <param name="Kind">The leaf kind the graph expects for <paramref name="Name"/>.</param>
/// <param name="Config">
/// The typed configuration a task-type node carries; <see langword="null"/> for a method leaf.
/// </param>
internal readonly record struct LeafRequirement(string Name, LeafKind Kind, BehaviorTaskConfig? Config = null);
