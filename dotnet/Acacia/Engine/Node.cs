using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>A live node in the current world.</summary>
public partial class Node : IEquatable<Node>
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
    /// <remarks>
    /// A node spawned earlier in the same script callback has no id until the callback's
    /// changes apply, so reading it throws until then.
    /// </remarks>
    public NodeId NodeId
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
                return new NodeId(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(buf, 16)));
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

    /// <summary>Render membership; multiple bits may be set.</summary>
    public RenderLayerMask RenderLayers
    {
        get
        {
            EnsureAlive();
            return NativeMethods.acacia_entity_get_render_layers(Inner);
        }
        set
        {
            EnsureAlive();
            var status = NativeMethods.acacia_entity_set_render_layers(Inner, value);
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

    /// <summary>
    /// The role this node names for itself, which its children are in too. A node that names none
    /// answers <see cref="RoleScope.Any"/>, also below a node that names one: this is the node's own
    /// setting, not its parent's.
    /// </summary>
    /// <remarks>
    /// Builds and Play leave out the nodes of the other role before a world runs, so changing the role
    /// in a running world would do nothing, and there is no setter.
    /// </remarks>
    public RoleScope Role
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                byte code;
                var status = NativeMethods.acacia_node_get_role(Inner, (IntPtr)(&code));
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Node role lookup failed", status));
                return RoleFromCode(code);
            }
        }
    }

    /// <summary>The role the native code <paramref name="code"/> stands for.</summary>
    internal static RoleScope RoleFromCode(byte code) => EnumGuards.RequireDefined((RoleScope)code, nameof(code));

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
                throw new InvalidOperationException(
                    "Native node child enumeration returned fewer children than the reported count."
                );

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
            throw new ArgumentException(
                "Destination enabled-state span is shorter than the node batch.",
                nameof(enabled)
            );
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
                    (UIntPtr)count
                );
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
                    (UIntPtr)count
                );
                ThrowIfBatchFailed(status, statuses, "Failed to write node enabled-state batch");
            }
        }
    }

    /// <summary>Read effective enabled state after parent inheritance for a batch of nodes.</summary>
    internal static void GetEnabledInTree(ReadOnlySpan<Node> nodes, Span<bool> enabled)
    {
        var count = nodes.Length;
        if (enabled.Length < count)
            throw new ArgumentException(
                "Destination enabled-state span is shorter than the node batch.",
                nameof(enabled)
            );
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
                    (UIntPtr)count
                );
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
                    (UIntPtr)count
                );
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
                    (UIntPtr)count
                );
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
                    (UIntPtr)count
                );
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
        int childrenPerNode
    )
    {
        var count = nodes.Length;
        if (counts.Length < count)
            throw new ArgumentException("Destination child-count span is shorter than the node batch.", nameof(counts));
        if (count == 0)
            return;

        int requiredOutput = RequiredBatchOutputLength(
            count,
            childrenPerNode,
            children.Length,
            nameof(childrenPerNode),
            nameof(children)
        );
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
                    (UIntPtr)count
                );
                ThrowIfFailed(status, "Failed to enumerate node children batch");
            }
        }

        CopyChildBatchResults(nativeCounts, nativeChildren, counts, children, count, childrenPerNode);
    }
}
