#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>
/// The entity an engine task acts on, as a task node's <c>Target</c> field holds it. The default is
/// the entity that owns the behavior graph; any other value is a name that
/// <see cref="AgentBrain.BindTarget"/> gives an entity.
/// </summary>
public readonly record struct TaskTarget(uint Value);
