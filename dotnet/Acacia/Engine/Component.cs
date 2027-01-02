using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// Base class for components authored on a Node. Managed components can be queried at runtime,
/// but runtime add/remove is intentionally not exposed. Scripts derive from <see cref="AcaciaScript"/>.
/// </summary>
public abstract class Component
{
    private protected Component() { }

    /// <summary>The advanced ECS reference for the entity this component is attached to.</summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public Entity Entity { get; internal set; }

    /// <summary>The node this component is attached to.</summary>
    public Node Node
    {
        get
        {
            EntityGuards.EnsureAlive(Entity);
            return global::Acacia.Engine.Node.FromEntity(Entity);
        }
    }

    /// <summary>Whether the owning node still exists.</summary>
    public bool IsAlive => Entity.IsAlive;

    /// <summary>
    /// Try to get a component or script of the given type on this node.
    /// ECS-backed components return stable wrappers keyed by entity generation and exact component kind.
    /// </summary>
    public bool TryGet<T>(out T? component)
        where T : Component => Node.TryGet(out component);

    /// <summary>
    /// Get a component or script of the given type on this node, or <c>null</c> when the exact component is absent.
    /// </summary>
    public T? Get<T>()
        where T : Component => TryGet<T>(out var component) ? component : null;

    /// <summary>Get another component or script attached to the same node, throwing if absent.</summary>
    public T Require<T>()
        where T : Component =>
        Get<T>()
        ?? throw new InvalidOperationException($"Node '{Node.Name}' does not have component {typeof(T).Name}.");
}
