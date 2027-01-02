using Acacia.Engine.Serialization;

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
                if (count < 0)
                    throw new InvalidOperationException("Invalid or unregistered tag query.");
                if (count == 0)
                    return Array.Empty<Node>();

                Entity[] entities = new Entity[count];
                fixed (Entity* ptr = entities)
                {
                    int written = NativeMethods.acacia_node_get_roots((IntPtr)ptr, count);
                    if (written < 0 || written > entities.Length)
                        throw new InvalidOperationException("Tag search changed during read.");
                    if (written == 0)
                        return Array.Empty<Node>();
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
    /// <remarks>
    /// Inside a script callback the spawned node is pending until the callback's changes
    /// apply: writes to it queue behind the spawn, reads see it unspawned, and
    /// <see cref="Node.NodeId"/> and <see cref="Node.Clone"/> throw until then.
    /// </remarks>
    public static Node Spawn(AssetRef<NodeAsset> asset, SpawnOptions options = default)
    {
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        using var loaded = Assets.Load(asset);
        return loaded.Asset.Spawn(options);
    }

    /// <summary>Spawn a node asset on a later engine tick and return the spawned root.</summary>
    /// <remarks>
    /// The spawn runs inside a script callback on that tick, so the returned node can be
    /// pending too until the callback's changes apply: writes to it queue behind the
    /// spawn, reads see it unspawned, and <see cref="Node.NodeId"/> and <see cref="Node.Clone"/>
    /// throw until then.
    /// </remarks>
    public static AcaciaAwaitable<Node> SpawnAsync(
        AssetRef<NodeAsset> asset,
        SpawnOptions options = default,
        CancellationToken ct = default
    )
    {
        RuntimeReferenceGuards.RequireAssetId(asset.Id, nameof(asset));
        options.Parent?.EnsureAlive();

        var continuation = new DeferredValueContinuation<Node>(() => Spawn(asset, options));
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable<Node>(continuation);
    }

    /// <summary>Spawn a preloaded node asset into the current world.</summary>
    /// <remarks>
    /// Inside a script callback the spawned node is pending until the callback's changes
    /// apply: writes to it queue behind the spawn, reads see it unspawned, and
    /// <see cref="Node.NodeId"/> and <see cref="Node.Clone"/> throw until then.
    /// </remarks>
    public static Node Spawn(NodeAsset asset, SpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(asset);
        return asset.Spawn(options);
    }

    /// <summary>Spawn a preloaded node asset on a later engine tick and return the spawned root.</summary>
    /// <remarks>
    /// The spawn runs inside a script callback on that tick, so the returned node can be
    /// pending too until the callback's changes apply: writes to it queue behind the
    /// spawn, reads see it unspawned, and <see cref="Node.NodeId"/> and <see cref="Node.Clone"/>
    /// throw until then.
    /// </remarks>
    public static AcaciaAwaitable<Node> SpawnAsync(
        NodeAsset asset,
        SpawnOptions options = default,
        CancellationToken ct = default
    )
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
            throw new SpawnException(SpawnError.InvalidPlacement, NativeErrors.Describe("Node creation failed."));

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
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBuf, 16));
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

    /// <summary>
    /// Find the first live node named <paramref name="name"/> (exact, case-sensitive),
    /// or <see langword="null"/>. A node inactive in the hierarchy (disabled itself or
    /// under a disabled ancestor) is skipped unless <paramref name="activity"/> is
    /// <see cref="ActivityPolicy.IncludeInactive"/>.
    /// </summary>
    public static Node? FindByName(string name, ActivityPolicy activity = ActivityPolicy.Active)
    {
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
        if (!EnumGuards.IsDefined(activity))
            throw new ArgumentOutOfRangeException(nameof(activity));
        unsafe
        {
            Entity entity;
            fixed (byte* ptr = bytes)
            {
                entity = NativeMethods.acacia_node_find_by_name((IntPtr)ptr, bytes.Length, (byte)activity);
            }
            return entity.Bits == 0 ? null : Node.FromEntity(entity);
        }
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

    /// <summary>Return all live nodes in a tag.</summary>
    public static IReadOnlyList<Node> FindTags(TagQuery query, ActivityPolicy activity)
    {
        ArgumentNullException.ThrowIfNull(query);
        if (!EnumGuards.IsDefined(activity))
            throw new ArgumentOutOfRangeException(nameof(activity));
        unsafe
        {
            byte[] tagBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(query.Encode() + "\0");
            int count;
            fixed (byte* tagPtr = tagBytes)
            {
                count = NativeMethods.acacia_node_find_tags(
                    (IntPtr)tagPtr,
                    tagBytes.Length - 1,
                    (byte)query.Mode,
                    (byte)query.Matching,
                    (byte)activity,
                    IntPtr.Zero,
                    0
                );
            }
            if (count < 0)
                throw new InvalidOperationException("Invalid or unregistered tag query.");
            if (count == 0)
                return Array.Empty<Node>();

            Entity[] entities = new Entity[count];
            fixed (byte* tagPtr = tagBytes)
            fixed (Entity* entPtr = entities)
            {
                int written = NativeMethods.acacia_node_find_tags(
                    (IntPtr)tagPtr,
                    tagBytes.Length - 1,
                    (byte)query.Mode,
                    (byte)query.Matching,
                    (byte)activity,
                    (IntPtr)entPtr,
                    count
                );
                if (written < 0 || written > entities.Length)
                    throw new InvalidOperationException("Tag search changed during read.");
                if (written == 0)
                    return Array.Empty<Node>();
                if (written < count)
                    count = written;
            }

            var nodes = new Node[count];
            for (int i = 0; i < count; i++)
                nodes[i] = Node.FromEntity(entities[i]);
            return nodes;
        }
    }

    /// <summary>Find live nodes for several tags into fixed-stride output slots.</summary>
    internal static void FindTagsBatch(
        ReadOnlySpan<TagId> tags,
        ActivityPolicy activity,
        Span<int> counts,
        Span<Node?> nodes,
        int nodesPerTag
    )
    {
        if (!EnumGuards.IsDefined(activity))
            throw new ArgumentOutOfRangeException(nameof(activity));
        int tagCount = tags.Length;
        if (counts.Length < tagCount)
            throw new ArgumentException("Destination count span is shorter than the tag batch.", nameof(counts));
        if (tagCount == 0)
            return;
        if (nodesPerTag < 0)
            throw new ArgumentOutOfRangeException(nameof(nodesPerTag), "Nodes per tag must be non-negative.");
        if (nodesPerTag > 0 && tagCount > nodes.Length / nodesPerTag)
            throw new ArgumentException("Destination node span is shorter than the batched tag stride.", nameof(nodes));

        var encoded = EncodeTagBatch(tags);
        var nativeCounts = new int[tagCount];
        int outputLength = tagCount * nodesPerTag;
        var nativeNodes = outputLength == 0 ? Array.Empty<Entity>() : new Entity[outputLength];

        unsafe
        {
            fixed (byte* bytesPtr = encoded.Bytes)
            fixed (int* offsetPtr = encoded.Offsets)
            fixed (int* lengthPtr = encoded.Lengths)
            fixed (Entity* nodePtr = nativeNodes)
            fixed (int* countPtr = nativeCounts)
            {
                var status = NativeMethods.acacia_node_find_tags_batch(
                    (IntPtr)bytesPtr,
                    encoded.Bytes.Length,
                    (IntPtr)offsetPtr,
                    (IntPtr)lengthPtr,
                    0,
                    0,
                    (byte)activity,
                    outputLength == 0 ? IntPtr.Zero : (IntPtr)nodePtr,
                    (IntPtr)countPtr,
                    nodesPerTag,
                    (UIntPtr)tagCount
                );
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Node tag batch lookup failed", status));
            }
        }

        CopyTagBatchResults(nativeCounts, nativeNodes, counts, nodes, tagCount, nodesPerTag);
    }

    internal static void ApplySpawnOptions(Node node, SpawnOptions options)
    {
        options.ValidatePlacementForRoot(node.Dimension, nameof(options));

        if (options.Pose2D is { } pose2D)
            ((Node2D)node).Transform2D.SetWorldPose(pose2D);
        else if (options.Pose3D is { } pose3D)
            ((Node3D)node).Transform3D.SetWorldPose(pose3D);
        if (options.Parent != null)
            node.Reparent(
                options.Parent,
                options.KeepWorldPose || options.Placement is not null
                    ? ReparentMode.KeepWorldPose
                    : ReparentMode.KeepLocalPose
            );
    }

    private static (byte[] Bytes, int[] Offsets, int[] Lengths) EncodeTagBatch(ReadOnlySpan<TagId> tags)
    {
        int count = tags.Length;
        var encodedTags = new byte[count][];
        var offsets = new int[count];
        var lengths = new int[count];
        int totalLength = 0;

        for (int i = 0; i < count; i++)
        {
            string tag = tags[i].RequireName(nameof(tags));
            byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(tag, $"{nameof(tags)}[{i}]");
            if (totalLength > int.MaxValue - bytes.Length)
                throw new ArgumentException("Encoded tag batch is too large.", nameof(tags));
            encodedTags[i] = bytes;
            lengths[i] = bytes.Length;
            totalLength += bytes.Length;
        }

        var tagBytes = new byte[totalLength];
        int offset = 0;
        for (int i = 0; i < count; i++)
        {
            byte[] bytes = encodedTags[i];
            offsets[i] = offset;
            Buffer.BlockCopy(bytes, 0, tagBytes, offset, bytes.Length);
            offset += bytes.Length;
        }

        return (tagBytes, offsets, lengths);
    }

    private static void CopyTagBatchResults(
        int[] nativeCounts,
        Entity[] nativeNodes,
        Span<int> counts,
        Span<Node?> nodes,
        int tagCount,
        int nodesPerTag
    )
    {
        for (int tagIndex = 0; tagIndex < tagCount; tagIndex++)
        {
            int total = Math.Max(nativeCounts[tagIndex], 0);
            counts[tagIndex] = total;

            int written = nodesPerTag == 0 ? 0 : Math.Min(total, nodesPerTag);
            int offset = tagIndex * nodesPerTag;
            for (int nodeIndex = 0; nodeIndex < written; nodeIndex++)
            {
                Entity entity = nativeNodes[offset + nodeIndex];
                nodes[offset + nodeIndex] = entity.Bits == 0 ? null : new Node(entity);
            }
        }
    }
}
