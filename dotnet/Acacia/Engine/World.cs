using System.Threading;

namespace Acacia.Engine;

/// <summary>Current-world node operations.</summary>
public static class World
{
    /// <summary>All live root nodes in the current world.</summary>
    public static IReadOnlyList<Node> Roots
    {
        get
        {
            unsafe
            {
                int count = NativeMethods.acacia_node_get_root_count();
                if (count <= 0) return Array.Empty<Node>();

                Entity[] entities = new Entity[count];
                fixed (Entity* ptr = entities)
                {
                    int written = NativeMethods.acacia_node_get_roots((IntPtr)ptr, count);
                    if (written <= 0) return Array.Empty<Node>();
                    if (written < count)
                        count = written;
                }

                var nodes = new Node[count];
                for (int i = 0; i < count; i++)
                    nodes[i] = Node.FromEntity(entities[i]);
                return nodes;
            }
        }
    }

    /// <summary>Spawn a node asset into the current world.</summary>
    public static Node Spawn(AssetRef<NodeAsset> asset, SpawnOptions options = default)
    {
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        using var loaded = Assets.Load(asset);
        return loaded.Asset.Spawn(options);
    }

    /// <summary>Spawn a node asset on a later engine tick and return the spawned root.</summary>
    public static AcaciaAwaitable<Node> SpawnAsync(
        AssetRef<NodeAsset> asset,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        options.Parent?.EnsureAlive();

        var continuation = new DeferredValueContinuation<Node>(() => Spawn(asset, options));
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable<Node>(continuation);
    }

    /// <summary>Spawn a preloaded node asset into the current world.</summary>
    public static Node Spawn(NodeAsset asset, SpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(asset);
        return asset.Spawn(options);
    }

    /// <summary>Spawn a preloaded node asset on a later engine tick and return the spawned root.</summary>
    public static AcaciaAwaitable<Node> SpawnAsync(
        NodeAsset asset,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(asset);
        return asset.SpawnAsync(options, ct);
    }

    /// <summary>
    /// Create a blank live node of the given dimension in the current world. A
    /// <see cref="NodeDimension.General"/> node has no transform of any kind, so
    /// supplying root placement for one is a caller error.
    /// </summary>
    public static Node CreateNode(NodeDimension dimension, SpawnOptions options = default)
    {
        EnumGuards.ThrowIfUndefined(dimension, nameof(dimension));
        options.ValidatePlacementForRoot(dimension, nameof(options));
        options.Parent?.EnsureAlive();

        Entity entity = NativeMethods.acacia_node_create_with_dimension((byte)dimension);
        if (entity.Bits == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Node creation failed."));

        var node = Node.FromEntity(entity);
        ApplySpawnOptions(node, options);
        return node;
    }

    /// <summary>Create a blank live node of the given dimension with an editor/display name.</summary>
    public static Node CreateNode(string name, NodeDimension dimension, SpawnOptions options = default)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));
        Node node = CreateNode(dimension, options);
        node.Name = name;
        return node;
    }

    /// <summary>Resolve a live node by stable id.</summary>
    public static unsafe bool TryGetNode(NodeId id, out Node? node)
    {
        if (id.IsEmpty)
        {
            node = null;
            return false;
        }

        byte* idBuf = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, idBuf);
        Entity entity;
        var status = NativeMethods.acacia_node_find_by_id((IntPtr)idBuf, (IntPtr)(&entity));
        if (status == StatusCode.Ok && entity.Bits != 0)
        {
            node = Node.FromEntity(entity);
            return true;
        }

        node = null;
        return false;
    }

    /// <summary>Resolve an absolute node path.</summary>
    public static Node? GetNode(NodePath path)
    {
        string[] segments = RuntimeReferenceGuards.RequirePathSegments(path, nameof(path), allowSelf: false);

        Node? current = null;
        foreach (var segment in segments)
        {
            if (current == null)
            {
                foreach (var root in Roots)
                {
                    if (root.Name == segment)
                    {
                        current = root;
                        break;
                    }
                }
            }
            else
            {
                current = current.GetNode(new NodePath(segment));
            }

            if (current == null)
                return null;
        }

        return current;
    }

    /// <summary>Return all live nodes in a group.</summary>
    public static IReadOnlyList<Node> GetNodesInGroup(string group)
    {
        RuntimeReferenceGuards.RequireName(group, nameof(group));
        unsafe
        {
            byte[] groupBytes = RuntimeReferenceGuards.GetUtf8Bytes(group, nameof(group));
            int count;
            fixed (byte* groupPtr = groupBytes)
            {
                count = NativeMethods.acacia_node_find_by_group((IntPtr)groupPtr, groupBytes.Length, IntPtr.Zero, 0);
            }
            if (count <= 0) return Array.Empty<Node>();

            Entity[] entities = new Entity[count];
            fixed (byte* groupPtr = groupBytes)
            fixed (Entity* entPtr = entities)
            {
                int written = NativeMethods.acacia_node_find_by_group(
                    (IntPtr)groupPtr,
                    groupBytes.Length,
                    (IntPtr)entPtr,
                    count);
                if (written <= 0) return Array.Empty<Node>();
                if (written < count)
                    count = written;
            }

            var nodes = new Node[count];
            for (int i = 0; i < count; i++)
                nodes[i] = Node.FromEntity(entities[i]);
            return nodes;
        }
    }

    /// <summary>Find live nodes for several groups into fixed-stride output slots.</summary>
    internal static void GetNodesInGroups(
        ReadOnlySpan<string> groups,
        Span<int> counts,
        Span<Node?> nodes,
        int nodesPerGroup)
    {
        int groupCount = groups.Length;
        if (counts.Length < groupCount)
            throw new ArgumentException("Destination count span is shorter than the group batch.", nameof(counts));
        if (groupCount == 0)
            return;
        if (nodesPerGroup < 0)
            throw new ArgumentOutOfRangeException(nameof(nodesPerGroup), "Nodes per group must be non-negative.");
        if (nodesPerGroup > 0 && groupCount > nodes.Length / nodesPerGroup)
            throw new ArgumentException("Destination node span is shorter than the batched group stride.", nameof(nodes));

        var encoded = EncodeGroupBatch(groups);
        var nativeCounts = new int[groupCount];
        int outputLength = groupCount * nodesPerGroup;
        var nativeNodes = outputLength == 0 ? Array.Empty<Entity>() : new Entity[outputLength];

        unsafe
        {
            fixed (byte* bytesPtr = encoded.Bytes)
            fixed (int* offsetPtr = encoded.Offsets)
            fixed (int* lengthPtr = encoded.Lengths)
            fixed (Entity* nodePtr = nativeNodes)
            fixed (int* countPtr = nativeCounts)
            {
                var status = NativeMethods.acacia_node_find_by_group_batch(
                    (IntPtr)bytesPtr,
                    encoded.Bytes.Length,
                    (IntPtr)offsetPtr,
                    (IntPtr)lengthPtr,
                    outputLength == 0 ? IntPtr.Zero : (IntPtr)nodePtr,
                    (IntPtr)countPtr,
                    nodesPerGroup,
                    (UIntPtr)groupCount);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Node group batch lookup failed", status));
            }
        }

        CopyGroupBatchResults(nativeCounts, nativeNodes, counts, nodes, groupCount, nodesPerGroup);
    }

    internal static void ApplySpawnOptions(Node node, SpawnOptions options)
    {
        options.ValidatePlacementForRoot(node.Dimension, nameof(options));

        if (options.Pose2D is { } pose2D)
            ((Node2D)node).Transform2D.SetWorldTransform(pose2D.Position, pose2D.Rotation, pose2D.Scale);
        else if (options.Pose3D is { } pose3D)
            ((Node3D)node).Transform3D.SetWorldPose(pose3D);
        else if (options.WorldPose is { } worldPose)
            ((Node3D)node).Transform3D.SetWorldPose(worldPose);

        if (options.Parent != null)
            node.Reparent(
                options.Parent,
                options.KeepWorldPose || options.HasPlacement
                    ? ReparentMode.KeepWorldPose
                    : ReparentMode.KeepLocalPose);
    }

    private static (byte[] Bytes, int[] Offsets, int[] Lengths) EncodeGroupBatch(ReadOnlySpan<string> groups)
    {
        int count = groups.Length;
        var encodedGroups = new byte[count][];
        var offsets = new int[count];
        var lengths = new int[count];
        int totalLength = 0;

        for (int i = 0; i < count; i++)
        {
            string group = groups[i];
            byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(group, $"{nameof(groups)}[{i}]");
            if (totalLength > int.MaxValue - bytes.Length)
                throw new ArgumentException("Encoded group batch is too large.", nameof(groups));
            encodedGroups[i] = bytes;
            lengths[i] = bytes.Length;
            totalLength += bytes.Length;
        }

        var groupBytes = new byte[totalLength];
        int offset = 0;
        for (int i = 0; i < count; i++)
        {
            byte[] bytes = encodedGroups[i];
            offsets[i] = offset;
            Buffer.BlockCopy(bytes, 0, groupBytes, offset, bytes.Length);
            offset += bytes.Length;
        }

        return (groupBytes, offsets, lengths);
    }

    private static void CopyGroupBatchResults(
        int[] nativeCounts,
        Entity[] nativeNodes,
        Span<int> counts,
        Span<Node?> nodes,
        int groupCount,
        int nodesPerGroup)
    {
        for (int groupIndex = 0; groupIndex < groupCount; groupIndex++)
        {
            int total = Math.Max(nativeCounts[groupIndex], 0);
            counts[groupIndex] = total;

            int written = nodesPerGroup == 0 ? 0 : Math.Min(total, nodesPerGroup);
            int offset = groupIndex * nodesPerGroup;
            for (int nodeIndex = 0; nodeIndex < written; nodeIndex++)
            {
                Entity entity = nativeNodes[offset + nodeIndex];
                nodes[offset + nodeIndex] = entity.Bits == 0 ? null : new Node(entity);
            }
        }
    }
}
