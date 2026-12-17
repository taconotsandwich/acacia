#nullable enable

using System.ComponentModel;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Resolves leaf names referenced by a behavior-graph descriptor to executable delegates.
/// </summary>
/// <remarks>
/// <para>
/// A descriptor is pure data: leaves (conditions, tasks, and actions) are referenced only by string
/// name. The <see cref="LeafTable"/> binds those names to delegates at runtime, keeping topology
/// serializable and logic resolved by name. The same table can be reused across many runners.
/// </para>
/// <para>
/// Three leaf kinds are supported:
/// <list type="bullet">
/// <item><description><b>Condition</b> — a <see cref="Func{Boolean}"/> evaluated as a transition guard or BT
/// <c>Condition</c>/<c>Guard</c>.</description></item>
/// <item><description><b>Task</b> — a <see cref="Func{LayerStatus}"/> ticked by a BT <c>Task</c> node; it may report
/// <see cref="LayerStatus.Running"/> across ticks.</description></item>
/// <item><description><b>Action</b> — an <see cref="Action"/> invoked by FSM
/// <c>onEnter</c>/<c>onUpdate</c>/<c>onExit</c> hooks (fire-and-forget).</description></item>
/// </list>
/// </para>
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class LeafTable
{
    private readonly Dictionary<string, Func<bool>> _conditions = new(StringComparer.Ordinal);
    private readonly Dictionary<string, Func<LayerStatus>> _tasks = new(StringComparer.Ordinal);
    private readonly Dictionary<string, Action> _actions = new(StringComparer.Ordinal);

    /// <summary>Registers a condition predicate under the supplied name.</summary>
    /// <param name="name">The unique condition name referenced by the descriptor.</param>
    /// <param name="fn">The predicate evaluated when the condition is queried.</param>
    /// <exception cref="ArgumentNullException">
    /// <paramref name="name"/> or <paramref name="fn"/> is <see langword="null"/>.
    /// </exception>
    /// <exception cref="ArgumentException">A condition with the same name already exists.</exception>
    public void Condition(string name, Func<bool> fn)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(fn);
        if (_conditions.ContainsKey(name))
        {
            throw new ArgumentException($"Condition '{name}' already exists.", nameof(name));
        }

        _conditions[name] = fn;
    }

    /// <summary>Registers a task delegate under the supplied name.</summary>
    /// <param name="name">The unique task name referenced by the descriptor.</param>
    /// <param name="fn">
    /// The delegate ticked when the task is active; may return <see cref="LayerStatus.Running"/>.
    /// </param>
    /// <exception cref="ArgumentNullException">
    /// <paramref name="name"/> or <paramref name="fn"/> is <see langword="null"/>.
    /// </exception>
    /// <exception cref="ArgumentException">A task with the same name already exists.</exception>
    public void Task(string name, Func<LayerStatus> fn)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(fn);
        if (_tasks.ContainsKey(name))
        {
            throw new ArgumentException($"Task '{name}' already exists.", nameof(name));
        }

        _tasks[name] = fn;
    }

    /// <summary>Registers an action delegate under the supplied name.</summary>
    /// <param name="name">The unique action name referenced by the descriptor.</param>
    /// <param name="fn">The delegate invoked when the action fires.</param>
    /// <exception cref="ArgumentNullException">
    /// <paramref name="name"/> or <paramref name="fn"/> is <see langword="null"/>.
    /// </exception>
    /// <exception cref="ArgumentException">An action with the same name already exists.</exception>
    public void Action(string name, Action fn)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(fn);
        if (_actions.ContainsKey(name))
        {
            throw new ArgumentException($"Action '{name}' already exists.", nameof(name));
        }

        _actions[name] = fn;
    }

    /// <summary>Attempts to resolve a registered condition.</summary>
    internal bool TryGetCondition(string name, out Func<bool> fn) => _conditions.TryGetValue(name, out fn!);

    /// <summary>Attempts to resolve a registered task.</summary>
    internal bool TryGetTask(string name, out Func<LayerStatus> fn) => _tasks.TryGetValue(name, out fn!);

    /// <summary>Attempts to resolve a registered action.</summary>
    internal bool TryGetAction(string name, out Action fn) => _actions.TryGetValue(name, out fn!);

    /// <summary>Gets a value indicating whether a condition with the supplied name is registered.</summary>
    internal bool HasCondition(string name) => _conditions.ContainsKey(name);

    /// <summary>Gets a value indicating whether a task with the supplied name is registered.</summary>
    internal bool HasTask(string name) => _tasks.ContainsKey(name);

    /// <summary>Gets a value indicating whether an action with the supplied name is registered.</summary>
    internal bool HasAction(string name) => _actions.ContainsKey(name);

    /// <summary>
    /// Gets a value indicating whether a leaf of the supplied <paramref name="kind"/> and <paramref name="name"/> is
    /// registered.
    /// </summary>
    /// <param name="name">The leaf name to look up.</param>
    /// <param name="kind">The leaf kind to look up.</param>
    /// <returns><see langword="true"/> if a matching leaf is registered.</returns>
    public bool Contains(string name, LeafKind kind)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        BehaviorGuards.RequireLeafKind(kind, nameof(kind));
        return kind switch
        {
            LeafKind.Condition => _conditions.ContainsKey(name),
            LeafKind.Task => _tasks.ContainsKey(name),
            LeafKind.Action => _actions.ContainsKey(name),
            _ => throw new ArgumentOutOfRangeException(nameof(kind), kind, "Unknown leaf kind."),
        };
    }

    /// <summary>
    /// Gets a value indicating whether a leaf with the supplied name is registered under <em>any</em>
    /// kind (condition, task, or action). Prefer <see cref="Contains(string, LeafKind)"/> when the
    /// graph reference is kind-specific.
    /// </summary>
    /// <param name="name">The leaf name to look up.</param>
    /// <returns><see langword="true"/> if a condition, task, or action with this name is registered.</returns>
    public bool Contains(string name)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        return _conditions.ContainsKey(name) || _tasks.ContainsKey(name) || _actions.ContainsKey(name);
    }
}
