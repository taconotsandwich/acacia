using System.Numerics;
using System.ComponentModel;
using System.Text;
using System.Threading;

namespace Acacia.Engine;

public enum ReparentMode
{
    KeepLocalPose = 0,
    KeepWorldPose = 1,
}

/// <summary>A live node in the current world.</summary>
public sealed class Node : IEquatable<Node>
{
    internal readonly Entity Inner;

    internal Node(Entity entity)
    {
        Inner = entity;
    }

    internal static Node? TryFromEntity(Entity entity)
    {
        if (entity.Bits == 0 || NativeMethods.acacia_node_is_node(entity) == 0)
            return null;

        return new Node(entity);
    }

    /// <summary>Stable live node identity. Use this instead of display-name lookup.</summary>
    public NodeId Id
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                byte* buf = stackalloc byte[16];
                var status = NativeMethods.acacia_node_get_id(Inner, (IntPtr)buf);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Node id lookup failed", status));
                return new NodeId(UuidConvert.FromBigEndian(buf));
            }
        }
    }

    /// <summary>Editor/display name. Not guaranteed unique.</summary>
    public string Name
    {
        get
        {
            if (!IsAlive) return string.Empty;
            unsafe
            {
                Span<byte> buf = stackalloc byte[256];
                int result;
                fixed (byte* ptr = buf)
                {
                    result = NativeMethods.acacia_entity_get_name(Inner, (IntPtr)ptr, buf.Length);
                }
                if (result <= 0) return string.Empty;
                return Encoding.UTF8.GetString(buf[..result]);
            }
        }
        set
        {
            EnsureAlive();
            unsafe
            {
                byte[] bytes = Encoding.UTF8.GetBytes(value);
                fixed (byte* ptr = bytes)
                {
                    var status = NativeMethods.acacia_entity_set_name(Inner, (IntPtr)ptr, bytes.Length);
                    if (status != StatusCode.Ok)
                        throw new InvalidOperationException(NativeErrors.Describe("Node rename failed", status));
                }
            }
        }
    }

    /// <summary>Whether the live node still exists.</summary>
    public bool IsAlive => EntityGuards.IsAlive(Inner);

    /// <summary>Local enabled state.</summary>
    public bool Enabled
    {
        get => IsAlive && NativeMethods.acacia_entity_get_active(Inner) != 0;
        set
        {
            EnsureAlive();
            var status = NativeMethods.acacia_entity_set_active(Inner, (byte)(value ? 1 : 0));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node enabled-state change failed", status));
        }
    }

    /// <summary>Effective enabled state after parent inheritance.</summary>
    public bool EnabledInTree => IsAlive && NativeMethods.acacia_entity_get_active_in_hierarchy(Inner) != 0;

    /// <summary>Filtering layer for renderer/physics systems.</summary>
    public int Layer
    {
        get => IsAlive ? NativeMethods.acacia_entity_get_layer(Inner) : 0;
        set
        {
            EnsureAlive();
            var status = NativeMethods.acacia_entity_set_layer(Inner, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node layer change failed", status));
        }
    }

    /// <summary>The 3D transform attached to this node.</summary>
    public Transform3D Transform3D => Require<Transform3D>();

    /// <summary>The 2D transform attached to this node.</summary>
    public Transform2D Transform2D => Require<Transform2D>();

    /// <summary>The parent node, or null if this is a world root.</summary>
    public Node? Parent
    {
        get
        {
            if (!IsAlive) return null;
            var parent = NativeMethods.acacia_entity_get_parent(Inner);
            return TryFromEntity(parent);
        }
    }

    /// <summary>The number of direct children.</summary>
    public int ChildCount => IsAlive ? NativeMethods.acacia_entity_get_child_count(Inner) : 0;

    public IReadOnlyList<Node> Children
    {
        get
        {
            if (!IsAlive)
                return Array.Empty<Node>();

            int count = ChildCount;
            var children = new Node[count];
            for (int i = 0; i < count; i++)
                children[i] = GetChild(i);
            return children;
        }
    }

    /// <summary>Advanced ECS reference for low-level systems.</summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public EntityRef Entity => new(Inner);

    /// <summary>Return a direct child by index.</summary>
    public Node GetChild(int index)
    {
        EnsureAlive();
        var child = NativeMethods.acacia_entity_get_child(Inner, index);
        return TryFromEntity(child) ?? throw new ArgumentOutOfRangeException(nameof(index));
    }

    /// <summary>Move this node under a new parent.</summary>
    public void Reparent(Node? parent, ReparentMode mode = ReparentMode.KeepWorldPose)
    {
        EnsureAlive();
        parent?.EnsureAlive();

        bool keepWorldPose = mode == ReparentMode.KeepWorldPose;
        NodePose? savedPose = keepWorldPose ? GetWorldPose() : null;
        var status = parent == null
            ? NativeMethods.acacia_entity_remove_parent(Inner)
            : NativeMethods.acacia_entity_set_parent(Inner, parent.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Node reparent failed", status));

        if (savedPose is { } pose)
            Transform3D.SetWorldPose(pose);
    }

    /// <summary>Spawn a node asset as a child of this node.</summary>
    public Node SpawnChild(AssetRef<NodeAsset> asset, SpawnOptions options = default)
    {
        EnsureAlive();
        var childOptions = options with { Parent = this };
        return World.Spawn(asset, childOptions);
    }

    /// <summary>Spawn a node asset with node overrides as a child of this node.</summary>
    public Node SpawnChild(
        AssetRef<NodeAsset> asset,
        NodeOverrideSet overrides,
        SpawnOptions options = default)
    {
        EnsureAlive();
        ArgumentNullException.ThrowIfNull(overrides);
        var childOptions = options with { Parent = this };
        return World.Spawn(asset, overrides, childOptions);
    }

    /// <summary>Spawn a node asset as a child on a later engine tick.</summary>
    public AcaciaAwaitable<Node> SpawnChildAsync(
        AssetRef<NodeAsset> asset,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        EnsureAlive();
        var childOptions = options with { Parent = this };
        return World.SpawnAsync(asset, childOptions, ct);
    }

    /// <summary>Spawn a node asset with node overrides as a child on a later engine tick.</summary>
    public AcaciaAwaitable<Node> SpawnChildAsync(
        AssetRef<NodeAsset> asset,
        NodeOverrideSet overrides,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        EnsureAlive();
        ArgumentNullException.ThrowIfNull(overrides);
        var childOptions = options with { Parent = this };
        return World.SpawnAsync(asset, overrides, childOptions, ct);
    }

    /// <summary>Deep-clone this live subtree, including runtime state.</summary>
    public Node Clone(SpawnOptions options = default)
    {
        EnsureAlive();
        options.Parent?.EnsureAlive();

        NodePose? requestedPose = options.WorldPose;
        if (requestedPose == null && options.Parent != null && options.KeepWorldPose)
            requestedPose = GetWorldPose();

        bool attachInNative = options.Parent != null && requestedPose == null;
        Node? nativeParent = attachInNative ? options.Parent : null;

        unsafe
        {
            ulong clonedBits = 0;
            var status = NativeMethods.acacia_node_clone(
                Inner.Bits,
                nativeParent?.Inner.Bits ?? 0,
                (byte)(nativeParent == null ? 0 : 1),
                requestedPose?.Position.X ?? 0f,
                requestedPose?.Position.Y ?? 0f,
                requestedPose?.Position.Z ?? 0f,
                requestedPose?.Rotation.X ?? 0f,
                requestedPose?.Rotation.Y ?? 0f,
                requestedPose?.Rotation.Z ?? 0f,
                requestedPose?.Rotation.W ?? 1f,
                (byte)(requestedPose.HasValue ? 1 : 0),
                (IntPtr)(&clonedBits));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node clone failed", status));

            var clone = new Node(new Entity { Bits = clonedBits });
            if (requestedPose is { } pose)
                clone.Transform3D.WorldScale = pose.Scale;
            if (!attachInNative && options.Parent != null)
                clone.Reparent(options.Parent);
            return clone;
        }
    }

    /// <summary>Destroy this live node and its descendants.</summary>
    public void Destroy()
    {
        if (!IsAlive)
            return;

        var status = NativeMethods.acacia_node_destroy(Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Node destroy failed", status));

        NativeComponentCache.RemoveEntity(Inner);
    }

    /// <summary>Destroy this live node and its descendants on a later engine tick.</summary>
    public AcaciaAwaitable DestroyAsync(CancellationToken ct = default)
    {
        if (!IsAlive)
            return new AcaciaAwaitable(new CompletedContinuation());

        var entity = Inner;
        var continuation = new DeferredActionContinuation(() =>
        {
            if (EntityGuards.IsAlive(entity))
                new Node(entity).Destroy();
        });
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable(continuation);
    }

    /// <summary>Destroy this live node and its descendants after a real-time delay.</summary>
    public void DestroyAfter(TimeSpan delay)
    {
        if (!IsAlive)
            return;

        var seconds = Math.Max(0f, (float)delay.TotalSeconds);
        var status = NativeMethods.acacia_node_destroy_deferred(Inner, seconds);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Node destroy failed", status));
    }

    /// <summary>
    /// Try to get a component or script attached to this node.
    /// ECS-backed components return stable wrappers keyed by entity generation and exact component kind.
    /// </summary>
    public bool TryGet<T>(out T? component) where T : Component
    {
        if (!IsAlive)
        {
            component = null;
            return false;
        }

        return ComponentRegistry.TryGet(Inner, out component);
    }

    /// <summary>Get a component or script attached to this node, or <c>null</c> when the exact component is absent.</summary>
    public T? Get<T>() where T : Component =>
        TryGet<T>(out var component) ? component : null;

    /// <summary>Get a required component or script, throwing if absent.</summary>
    public T Require<T>() where T : Component =>
        Get<T>() ?? throw new InvalidOperationException($"Node '{Name}' does not have component {typeof(T).Name}.");

    /// <summary>Resolve a relative child path from this node.</summary>
    public Node? GetNode(NodePath path)
    {
        if (!IsAlive) return null;
        if (string.IsNullOrWhiteSpace(path.Value)) return this;

        Node? current = this;
        foreach (var segment in path.Value.Split('/', StringSplitOptions.RemoveEmptyEntries))
        {
            current = current?.FindDirectChild(segment);
            if (current == null)
                return null;
        }

        return current;
    }

    public bool TryGetNode(NodePath path, out Node? node)
    {
        node = GetNode(path);
        return node != null;
    }

    /// <summary>Add this node to a multi-membership group.</summary>
    public void AddToGroup(string group)
    {
        EnsureAlive();
        WithUtf8(group, (ptr, len) =>
        {
            var status = NativeMethods.acacia_node_group_add(Inner, ptr, len);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node group add failed", status));
        });
    }

    /// <summary>Remove this node from a group.</summary>
    public void RemoveFromGroup(string group)
    {
        EnsureAlive();
        WithUtf8(group, (ptr, len) =>
        {
            var status = NativeMethods.acacia_node_group_remove(Inner, ptr, len);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node group remove failed", status));
        });
    }

    /// <summary>Return whether this node belongs to a group.</summary>
    public bool IsInGroup(string group)
    {
        if (!IsAlive) return false;
        return WithUtf8(group, (ptr, len) => NativeMethods.acacia_node_group_contains(Inner, ptr, len) != 0);
    }

    public bool Equals(Node? other) => other != null && Inner.Bits == other.Inner.Bits;
    public override bool Equals(object? obj) => obj is Node node && Equals(node);
    public override int GetHashCode() => Inner.Bits.GetHashCode();
    public override string ToString() => $"Node({Name})";

    internal void EnsureAlive()
    {
        EntityGuards.EnsureAlive(Inner);
    }

    private NodePose GetWorldPose()
    {
        var (position, rotation, scale) = Transform3D.GetWorldTransform();
        return new NodePose(position, rotation, scale);
    }

    private Node? FindDirectChild(string name)
    {
        int count = ChildCount;
        for (int i = 0; i < count; i++)
        {
            var child = GetChild(i);
            if (child.Name == name)
                return child;
        }

        return null;
    }

    private static unsafe void WithUtf8(string value, Action<IntPtr, int> action)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        fixed (byte* ptr = bytes)
        {
            action((IntPtr)ptr, bytes.Length);
        }
    }

    private static unsafe T WithUtf8<T>(string value, Func<IntPtr, int, T> action)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        fixed (byte* ptr = bytes)
        {
            return action((IntPtr)ptr, bytes.Length);
        }
    }
}
