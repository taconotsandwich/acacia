using System.Numerics;
using System.ComponentModel;
using System.Threading;

namespace Acacia.Engine;

public enum ReparentMode
{
    KeepLocalPose = 0,
    KeepWorldPose = 1,
}

/// <summary>A live node in the current world.</summary>
public class Node : IEquatable<Node>
{
    internal readonly Entity Inner;

    internal Node(Entity entity)
    {
        Inner = entity;
    }

    internal static Node FromEntity(Entity entity)
    {
        var dimension = ReadDimension(entity);
        return dimension switch
        {
            NodeDimension.General => new Node(entity),
            NodeDimension.D2 => new Node2D(entity),
            NodeDimension.D3 => new Node3D(entity),
            _ => throw new InvalidOperationException($"Unknown node dimension code {(byte)dimension}."),
        };
    }

    internal static Node? TryFromEntity(Entity entity)
    {
        if (entity.Bits == 0 || NativeMethods.acacia_node_is_node(entity) == 0)
            return null;

        return FromEntity(entity);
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
            EnsureAlive();
            unsafe
            {
                int required = NativeMethods.acacia_entity_get_name(Inner, IntPtr.Zero, 0);
                if (required == 0)
                    return string.Empty;

                int length = required < 0 ? -required : required;
                byte[] bytes = new byte[length];
                fixed (byte* ptr = bytes)
                {
                    int written = NativeMethods.acacia_entity_get_name(Inner, (IntPtr)ptr, bytes.Length);
                    if (written < 0 || written > bytes.Length)
                        throw new InvalidOperationException("Native node name buffer contract was violated.");
                    return RuntimeReferenceGuards.GetUtf8String(bytes.AsSpan(0, written));
                }
            }
        }
        set
        {
            RuntimeReferenceGuards.RequireName(value, nameof(value));
            EnsureAlive();
            unsafe
            {
                byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(value, nameof(value));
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
        get
        {
            EnsureAlive();
            return NativeMethods.acacia_entity_get_active(Inner) != 0;
        }
        set
        {
            EnsureAlive();
            var status = NativeMethods.acacia_entity_set_active(Inner, (byte)(value ? 1 : 0));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node enabled-state change failed", status));
        }
    }

    /// <summary>Effective enabled state after parent inheritance.</summary>
    public bool EnabledInTree
    {
        get
        {
            EnsureAlive();
            return NativeMethods.acacia_entity_get_active_in_hierarchy(Inner) != 0;
        }
    }

    /// <summary>Filtering layer for renderer/physics systems.</summary>
    public int Layer
    {
        get
        {
            EnsureAlive();
            return NativeMethods.acacia_entity_get_layer(Inner);
        }
        set
        {
            EnsureAlive();
            var status = NativeMethods.acacia_entity_set_layer(Inner, value);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node layer change failed", status));
        }
    }

    /// <summary>The dimension kind this node was created with. Fixed for the node's lifetime.</summary>
    public NodeDimension Dimension
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                byte code;
                var status = NativeMethods.acacia_node_get_dimension(Inner, (IntPtr)(&code));
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Node dimension lookup failed", status));
                return (NodeDimension)code;
            }
        }
    }

    /// <summary>The parent node, or null if this is a world root.</summary>
    public Node? Parent
    {
        get
        {
            EnsureAlive();
            var parent = NativeMethods.acacia_entity_get_parent(Inner);
            return TryFromEntity(parent);
        }
    }

    /// <summary>The number of direct children.</summary>
    public int ChildCount
    {
        get
        {
            EnsureAlive();
            int count = NativeMethods.acacia_entity_get_child_count(Inner);
            if (count < 0)
                throw new InvalidOperationException("Native node child count must be non-negative.");
            return count;
        }
    }

    public IReadOnlyList<Node> Children
    {
        get
        {
            int count = ChildCount;
            if (count == 0)
                return Array.Empty<Node>();

            var childSlots = new Node?[count];
            var counts = new int[1];
            GetChildrenInternal(new[] { this }, counts, childSlots, count);
            if (counts[0] != count)
                throw new InvalidOperationException("Native node child enumeration returned fewer children than the reported count.");

            var children = new Node[count];
            for (int i = 0; i < count; i++)
            {
                children[i] = childSlots[i]
                    ?? throw new InvalidOperationException("Native node child enumeration returned a null child.");
            }
            return children;
        }
    }

    /// <summary>Read local enabled state for a batch of nodes.</summary>
    internal static void GetEnabled(ReadOnlySpan<Node> nodes, Span<bool> enabled)
    {
        var count = nodes.Length;
        if (enabled.Length < count)
            throw new ArgumentException("Destination enabled-state span is shorter than the node batch.", nameof(enabled));
        if (count == 0)
            return;

        var entities = new Entity[count];
        var nativeValues = new byte[count];
        FillEntityBatch(nodes, entities);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (byte* valuePtr = nativeValues)
            {
                var status = NativeMethods.acacia_entity_get_active_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)valuePtr,
                    (UIntPtr)count);
                ThrowIfFailed(status, "Failed to read node enabled-state batch");
            }
        }

        CopyBoolBatch(nativeValues, enabled, count);
    }

    /// <summary>Set local enabled state for a batch of nodes.</summary>
    internal static void SetEnabled(ReadOnlySpan<Node> nodes, ReadOnlySpan<bool> enabled)
    {
        if (nodes.Length != enabled.Length)
            throw new ArgumentException("Node and enabled-state batches must have the same length.", nameof(enabled));

        var count = nodes.Length;
        if (count == 0)
            return;

        var entities = new Entity[count];
        var nativeValues = new byte[count];
        var statuses = new StatusCode[count];
        FillEntityBatch(nodes, entities);
        FillBoolBatch(enabled, nativeValues);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (byte* valuePtr = nativeValues)
            fixed (StatusCode* statusPtr = statuses)
            {
                var status = NativeMethods.acacia_entity_set_active_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)valuePtr,
                    (IntPtr)statusPtr,
                    (UIntPtr)count);
                ThrowIfBatchFailed(status, statuses, "Failed to write node enabled-state batch");
            }
        }
    }

    /// <summary>Read effective enabled state after parent inheritance for a batch of nodes.</summary>
    internal static void GetEnabledInTree(ReadOnlySpan<Node> nodes, Span<bool> enabled)
    {
        var count = nodes.Length;
        if (enabled.Length < count)
            throw new ArgumentException("Destination enabled-state span is shorter than the node batch.", nameof(enabled));
        if (count == 0)
            return;

        var entities = new Entity[count];
        var nativeValues = new byte[count];
        FillEntityBatch(nodes, entities);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (byte* valuePtr = nativeValues)
            {
                var status = NativeMethods.acacia_entity_get_active_in_hierarchy_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)valuePtr,
                    (UIntPtr)count);
                ThrowIfFailed(status, "Failed to read node tree-enabled-state batch");
            }
        }

        CopyBoolBatch(nativeValues, enabled, count);
    }

    /// <summary>Read parents for a batch of nodes.</summary>
    internal static void GetParents(ReadOnlySpan<Node> nodes, Span<Node?> parents)
    {
        var count = nodes.Length;
        if (parents.Length < count)
            throw new ArgumentException("Destination parent span is shorter than the node batch.", nameof(parents));
        if (count == 0)
            return;

        var entities = new Entity[count];
        var nativeParents = new Entity[count];
        FillEntityBatch(nodes, entities);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (Entity* parentPtr = nativeParents)
            {
                var status = NativeMethods.acacia_entity_get_parent_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)parentPtr,
                    (UIntPtr)count);
                ThrowIfFailed(status, "Failed to read node parent batch");
            }
        }

        for (var i = 0; i < count; i++)
            parents[i] = FromHierarchyEntity(nativeParents[i]);
    }

    /// <summary>Read direct child counts for a batch of nodes.</summary>
    internal static void GetChildCounts(ReadOnlySpan<Node> nodes, Span<int> counts)
    {
        var count = nodes.Length;
        if (counts.Length < count)
            throw new ArgumentException("Destination child-count span is shorter than the node batch.", nameof(counts));
        if (count == 0)
            return;

        var entities = new Entity[count];
        var nativeCounts = new int[count];
        FillEntityBatch(nodes, entities);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (int* countPtr = nativeCounts)
            {
                var status = NativeMethods.acacia_entity_get_child_count_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)countPtr,
                    (UIntPtr)count);
                ThrowIfFailed(status, "Failed to read node child-count batch");
            }
        }

        for (var i = 0; i < count; i++)
            counts[i] = nativeCounts[i];
    }

    /// <summary>Read direct children for a batch of parent/index pairs.</summary>
    internal static void GetChildrenAt(ReadOnlySpan<Node> nodes, ReadOnlySpan<int> indices, Span<Node?> children)
    {
        if (nodes.Length != indices.Length)
            throw new ArgumentException("Node and child-index batches must have the same length.", nameof(indices));

        var count = nodes.Length;
        if (children.Length < count)
            throw new ArgumentException("Destination child span is shorter than the node batch.", nameof(children));
        if (count == 0)
            return;

        var entities = new Entity[count];
        var nativeIndices = indices.ToArray();
        var nativeChildren = new Entity[count];
        FillEntityBatch(nodes, entities);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (int* indexPtr = nativeIndices)
            fixed (Entity* childPtr = nativeChildren)
            {
                var status = NativeMethods.acacia_entity_get_child_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)indexPtr,
                    (IntPtr)childPtr,
                    (UIntPtr)count);
                ThrowIfFailed(status, "Failed to read node child batch");
            }
        }

        for (var i = 0; i < count; i++)
            children[i] = FromHierarchyEntity(nativeChildren[i]);
    }

    /// <summary>Read direct children for a batch of parents into fixed-stride output slots.</summary>
    internal static void GetChildrenInternal(
        ReadOnlySpan<Node> nodes,
        Span<int> counts,
        Span<Node?> children,
        int childrenPerNode)
    {
        var count = nodes.Length;
        if (counts.Length < count)
            throw new ArgumentException("Destination child-count span is shorter than the node batch.", nameof(counts));
        if (count == 0)
            return;

        int requiredOutput = RequiredBatchOutputLength(count, childrenPerNode, children.Length, nameof(childrenPerNode), nameof(children));
        var entities = new Entity[count];
        var nativeChildren = new Entity[requiredOutput];
        var nativeCounts = new int[count];
        FillEntityBatch(nodes, entities);

        unsafe
        {
            fixed (Entity* entityPtr = entities)
            fixed (Entity* childPtr = nativeChildren)
            fixed (int* countPtr = nativeCounts)
            {
                var status = NativeMethods.acacia_entity_get_children_batch(
                    (IntPtr)entityPtr,
                    (IntPtr)childPtr,
                    (IntPtr)countPtr,
                    childrenPerNode,
                    (UIntPtr)count);
                ThrowIfFailed(status, "Failed to enumerate node children batch");
            }
        }

        CopyChildBatchResults(nativeCounts, nativeChildren, counts, children, count, childrenPerNode);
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
    /// <remarks>
    /// A general node has no world pose, so <see cref="ReparentMode.KeepWorldPose"/>
    /// is ignored for one and the reparent is performed plainly. A dimensional node
    /// restores its world pose with the math of its own dimension. The native
    /// <c>set_parent</c> guard rejects edges that violate the strict hierarchy rules
    /// (e.g. a 2D node under a 3D parent) with <see cref="StatusCode.DimensionMismatch"/>.
    /// </remarks>
    public void Reparent(Node? parent, ReparentMode mode = ReparentMode.KeepWorldPose)
    {
        EnumGuards.ThrowIfUndefined(mode, nameof(mode));
        EnsureAlive();
        parent?.EnsureAlive();

        // A general node has no transform of any kind, so there is nothing to keep.
        bool keepWorldPose = mode == ReparentMode.KeepWorldPose && Dimension != NodeDimension.General;

        NodePose? saved3D = null;
        (System.Numerics.Vector2 Position, float Rotation, System.Numerics.Vector2 Scale)? saved2D = null;
        if (keepWorldPose)
        {
            if (Dimension == NodeDimension.D2)
                saved2D = Require<Transform2D>().GetWorldTransform();
            else
                saved3D = Require<Transform3D>().WorldPose;
        }

        var status = parent == null
            ? NativeMethods.acacia_entity_remove_parent(Inner)
            : NativeMethods.acacia_entity_set_parent(Inner, parent.Inner);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Node reparent failed", status));

        if (saved3D is { } pose3D)
            Require<Transform3D>().SetWorldPose(pose3D);
        else if (saved2D is { } pose2D)
            Require<Transform2D>().SetWorldTransform(pose2D.Position, pose2D.Rotation, pose2D.Scale);
    }

    /// <summary>Spawn a node asset as a child of this node.</summary>
    public Node SpawnChild(AssetRef<NodeAsset> asset, SpawnOptions options = default)
    {
        EnsureAlive();
        var childOptions = options with { Parent = this };
        return World.Spawn(asset, childOptions);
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

    /// <summary>Deep-clone this live subtree, including runtime state.</summary>
    /// <remarks>
    /// Pose plumbing dispatches on this node's dimension. A general root has no
    /// transform, so root placement for one is a caller error and
    /// <see cref="SpawnOptions.KeepWorldPose"/> is a no-op. A 2D root applies
    /// explicit 2D placement with 2D math; a 3D root takes the 3D pose-override
    /// path. The native clone rejects attaching the clone under a
    /// dimension-mismatched parent with <see cref="StatusCode.DimensionMismatch"/>.
    /// </remarks>
    public Node Clone(SpawnOptions options = default)
    {
        EnsureAlive();
        options.Parent?.EnsureAlive();

        var dimension = Dimension;
        options.ValidatePlacementForRoot(dimension, nameof(options));

        bool hasRequested3DPose = false;
        Vector3 requested3DPosition = Vector3.Zero;
        Quaternion requested3DRotation = Quaternion.Identity;
        Vector3 requested3DScale = Vector3.One;
        if (options.Pose3D is { } pose3D)
        {
            hasRequested3DPose = true;
            requested3DPosition = pose3D.Position;
            requested3DRotation = pose3D.Rotation;
            requested3DScale = pose3D.Scale;
        }
        else if (options.WorldPose is { } worldPose)
        {
            hasRequested3DPose = true;
            requested3DPosition = worldPose.Position;
            requested3DRotation = worldPose.Rotation;
            requested3DScale = worldPose.Scale;
        }

        bool keepWorldPose2D =
            dimension == NodeDimension.D2
            && options.Parent != null
            && options.KeepWorldPose
            && !options.Pose2D.HasValue;
        if (!hasRequested3DPose
            && dimension == NodeDimension.D3
            && options.Parent != null
            && options.KeepWorldPose)
        {
            var sourcePose = Require<Transform3D>().WorldPose;
            hasRequested3DPose = true;
            requested3DPosition = sourcePose.Position;
            requested3DRotation = sourcePose.Rotation;
            requested3DScale = sourcePose.Scale;
        }

        bool attachInNative = options.Parent != null
            && !hasRequested3DPose
            && !options.Pose2D.HasValue;
        Node? nativeParent = attachInNative ? options.Parent : null;

        // For a 2D keep-world-pose clone, capture the source's world transform before
        // the clone attaches so it can be restored with 2D math afterwards.
        (System.Numerics.Vector2 Position, float Rotation, System.Numerics.Vector2 Scale)? saved2D =
            keepWorldPose2D ? Require<Transform2D>().GetWorldTransform() : null;

        unsafe
        {
            ulong clonedBits = 0;
            var status = NativeMethods.acacia_node_clone(
                Inner.Bits,
                nativeParent?.Inner.Bits ?? 0,
                (byte)(nativeParent == null ? 0 : 1),
                requested3DPosition.X,
                requested3DPosition.Y,
                requested3DPosition.Z,
                requested3DRotation.X,
                requested3DRotation.Y,
                requested3DRotation.Z,
                requested3DRotation.W,
                (byte)(hasRequested3DPose ? 1 : 0),
                (IntPtr)(&clonedBits));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node clone failed", status));

            var clone = FromEntity(new Entity { Bits = clonedBits });
            if (hasRequested3DPose)
                clone.Require<Transform3D>().WorldScale = requested3DScale;
            if (options.Pose2D is { } pose2D)
                clone.Require<Transform2D>().SetWorldTransform(pose2D.Position, pose2D.Rotation, pose2D.Scale);
            if (!attachInNative && options.Parent != null)
                clone.Reparent(options.Parent);
            if (saved2D is { } savedPose2D)
                clone.Require<Transform2D>().SetWorldTransform(
                    savedPose2D.Position,
                    savedPose2D.Rotation,
                    savedPose2D.Scale);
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

    /// <summary>Destroy live nodes and their descendants in a batch.</summary>
    internal static unsafe void Destroy(ReadOnlySpan<Node> nodes)
    {
        int count = nodes.Length;
        if (count == 0)
            return;

        var entities = new Entity[count];
        var statuses = new StatusCode[count];
        FillEntityBatch(nodes, entities);

        fixed (Entity* entityPtr = entities)
        fixed (StatusCode* statusPtr = statuses)
        {
            StatusCode status = NativeMethods.acacia_node_destroy_batch(
                (IntPtr)entityPtr,
                (IntPtr)statusPtr,
                (UIntPtr)count);
            ThrowIfDestroyBatchFailed(status, statuses, "Node destroy batch failed");
        }

        for (int i = 0; i < count; i++)
        {
            if (statuses[i] == StatusCode.Ok)
                NativeComponentCache.RemoveEntity(entities[i]);
        }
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
                FromEntity(entity).Destroy();
        });
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable(continuation);
    }

    /// <summary>Destroy this live node and its descendants after a real-time delay.</summary>
    public void DestroyAfter(TimeSpan delay)
    {
        RuntimeReferenceGuards.RequireNonNegativeDelay(delay, nameof(delay));
        if (!IsAlive)
            return;

        var seconds = (float)delay.TotalSeconds;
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
        Get<T>() ?? throw new InvalidOperationException(
            $"Node '{Name}' (dimension {TryGetDimension()}) does not have component {typeof(T).Name}.");

    /// <summary>Resolve a relative child path from this node.</summary>
    public Node? GetNode(NodePath path)
    {
        string[] segments = RuntimeReferenceGuards.RequirePathSegments(path, nameof(path), allowSelf: true);
        if (!IsAlive) return null;
        if (segments.Length == 0) return this;

        Node? current = this;
        foreach (var segment in segments)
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
        RuntimeReferenceGuards.RequireName(group, nameof(group));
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
        RuntimeReferenceGuards.RequireName(group, nameof(group));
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
        RuntimeReferenceGuards.RequireName(group, nameof(group));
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

    private static NodeDimension ReadDimension(Entity entity)
    {
        EntityGuards.EnsureAlive(entity);
        unsafe
        {
            byte code;
            var status = NativeMethods.acacia_node_get_dimension(entity, (IntPtr)(&code));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node dimension lookup failed", status));
            var dimension = (NodeDimension)code;
            EnumGuards.ThrowIfUndefined(dimension, nameof(NodeDimension));
            return dimension;
        }
    }

    /// <summary>
    /// Read this node's dimension for diagnostics, returning a placeholder
    /// rather than throwing. Used only on the <see cref="Require{T}"/> failure path.
    /// </summary>
    private string TryGetDimension()
    {
        if (!IsAlive)
            return "unknown";

        unsafe
        {
            byte code;
            var status = NativeMethods.acacia_node_get_dimension(Inner, (IntPtr)(&code));
            return status == StatusCode.Ok ? ((NodeDimension)code).ToString() : "unknown";
        }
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

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void ThrowIfBatchFailed(StatusCode status, StatusCode[] statuses, string message)
    {
        if (status == StatusCode.Ok)
            return;

        for (var i = 0; i < statuses.Length; i++)
        {
            if (statuses[i] != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe($"{message} at index {i}", statuses[i]));
        }

        throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void ThrowIfDestroyBatchFailed(StatusCode status, StatusCode[] statuses, string message)
    {
        if (status == StatusCode.Ok)
            return;

        for (var i = 0; i < statuses.Length; i++)
        {
            if (statuses[i] != StatusCode.Ok && statuses[i] != StatusCode.EntityDead)
                throw new InvalidOperationException(NativeErrors.Describe($"{message} at index {i}", statuses[i]));
        }

        if (status != StatusCode.EntityDead)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    private static void FillEntityBatch(ReadOnlySpan<Node> nodes, Span<Entity> entities)
    {
        for (var i = 0; i < nodes.Length; i++)
        {
            var node = nodes[i];
            if (node is null)
                throw new ArgumentException("Node batch contains a null node.", nameof(nodes));
            entities[i] = node.Inner;
        }
    }

    private static void FillBoolBatch(ReadOnlySpan<bool> values, Span<byte> nativeValues)
    {
        for (var i = 0; i < values.Length; i++)
            nativeValues[i] = (byte)(values[i] ? 1 : 0);
    }

    private static void CopyBoolBatch(ReadOnlySpan<byte> nativeValues, Span<bool> values, int count)
    {
        for (var i = 0; i < count; i++)
            values[i] = nativeValues[i] != 0;
    }

    private static int RequiredBatchOutputLength(
        int count,
        int resultsPerNode,
        int outputLength,
        string resultsPerNodeName,
        string outputName)
    {
        if (resultsPerNode <= 0)
            throw new ArgumentOutOfRangeException(resultsPerNodeName, "Results per node must be greater than zero.");
        if (count > outputLength / resultsPerNode)
            throw new ArgumentException("Output span is shorter than the batched node stride.", outputName);
        return count * resultsPerNode;
    }

    private static void CopyChildBatchResults(
        int[] nativeCounts,
        Entity[] nativeChildren,
        Span<int> counts,
        Span<Node?> children,
        int queryCount,
        int childrenPerNode)
    {
        for (var queryIndex = 0; queryIndex < queryCount; queryIndex++)
        {
            int written = Math.Clamp(nativeCounts[queryIndex], 0, childrenPerNode);
            counts[queryIndex] = written;
            int offset = queryIndex * childrenPerNode;
            for (var childIndex = 0; childIndex < written; childIndex++)
                children[offset + childIndex] = FromHierarchyEntity(nativeChildren[offset + childIndex]);
        }
    }

    private static Node? FromHierarchyEntity(Entity entity) =>
        entity.Bits == 0 ? null : new Node(entity);

    private static unsafe void WithUtf8(string value, Action<IntPtr, int> action)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(value, nameof(value));
        fixed (byte* ptr = bytes)
        {
            action((IntPtr)ptr, bytes.Length);
        }
    }

    private static unsafe T WithUtf8<T>(string value, Func<IntPtr, int, T> action)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(value, nameof(value));
        fixed (byte* ptr = bytes)
        {
            return action((IntPtr)ptr, bytes.Length);
        }
    }
}

/// <summary>A live 2D node. Only 2D nodes expose a 2D transform.</summary>
public sealed class Node2D : Node
{
    internal Node2D(Entity entity)
        : base(entity)
    {
    }

    /// <summary>The 2D transform attached to this node.</summary>
    public Transform2D Transform2D => Require<Transform2D>();
}

/// <summary>A live 3D node. Only 3D nodes expose a 3D transform.</summary>
public sealed class Node3D : Node
{
    internal Node3D(Entity entity)
        : base(entity)
    {
    }

    /// <summary>The 3D transform attached to this node.</summary>
    public Transform3D Transform3D => Require<Transform3D>();
}
