using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// Base class for components authored on a Node. Managed components can be queried at runtime,
/// but runtime add/remove is intentionally not exposed.
/// </summary>
public abstract class Component
{
    /// <summary>The component's own enable bit, independent of its node's activity.</summary>
    public bool Enabled
    {
        get
        {
            if (this is AcaciaScript script)
                return script.ReadEnabled();
            EntityGuards.EnsureAlive(Entity.Inner);
            unsafe
            {
                byte enabled;
                var status = NativeMethods.acacia_component_get_enabled(
                    Entity.Inner, (uint)ComponentRegistry.NativeKind(this), (nint)(&enabled));
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Component enable-state read failed", status));
                return RuntimeReferenceGuards.ReadBoolByte(enabled, nameof(Enabled));
            }
        }
        set
        {
            if (this is AcaciaScript script)
            {
                script.WriteEnabled(value);
                return;
            }
            EntityGuards.EnsureAlive(Entity.Inner);
            var status = NativeMethods.acacia_component_set_enabled(
                Entity.Inner, (uint)ComponentRegistry.NativeKind(this), (byte)(value ? 1 : 0));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Component enable-state change failed", status));
        }
    }

    /// <summary>The advanced ECS reference for the entity this component is attached to.</summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public EntityRef Entity { get; internal set; }

    /// <summary>The node this component is attached to.</summary>
    public Node Node
    {
        get
        {
            EntityGuards.EnsureAlive(Entity.Inner);
            return global::Acacia.Engine.Node.FromEntity(Entity.Inner);
        }
    }

    /// <summary>Whether the owning node still exists.</summary>
    public bool IsAlive => Entity.IsAlive;

    /// <summary>
    /// Try to get a component or script of the given type on this node.
    /// ECS-backed components return stable wrappers keyed by entity generation and exact component kind.
    /// </summary>
    public bool TryGet<T>(out T? component) where T : Component =>
        Node.TryGet(out component);

    /// <summary>Get a component or script of the given type on this node, or <c>null</c> when the exact component is absent.</summary>
    public T? Get<T>() where T : Component =>
        TryGet<T>(out var component) ? component : null;

    /// <summary>Get another component or script attached to the same node, throwing if absent.</summary>
    public T Require<T>() where T : Component =>
        Get<T>() ?? throw new InvalidOperationException(
            $"Node '{Node.Name}' does not have component {typeof(T).Name}.");
}

public interface IComponent3D
{
    Transform3D Transform3D { get; }
}

public interface IComponent2D
{
    Transform2D Transform2D { get; }
}

public abstract class Component3D : Component, IComponent3D
{
    public Transform3D Transform3D { get; internal set; } = null!;
}

public abstract class Component2D : Component, IComponent2D
{
    public Transform2D Transform2D { get; internal set; } = null!;
}
