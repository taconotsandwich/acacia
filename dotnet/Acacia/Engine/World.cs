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
                    nodes[i] = new Node(entities[i]);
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
    /// supplying <see cref="SpawnOptions.WorldPose"/> for one is a caller error.
    /// </summary>
    public static Node CreateNode(NodeDimension dimension, SpawnOptions options = default)
    {
        EnumGuards.ThrowIfUndefined(dimension, nameof(dimension));
        if (options.WorldPose is { } worldPose)
        {
            if (dimension == NodeDimension.General)
                throw new ArgumentException(
                    "A general node has no transform, so it cannot be placed with a world pose.",
                    nameof(options));
            RuntimeReferenceGuards.RequireNodePose(worldPose, nameof(options.WorldPose));
        }
        options.Parent?.EnsureAlive();

        Entity entity = NativeMethods.acacia_node_create_with_dimension((byte)dimension);
        if (entity.Bits == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Node creation failed."));

        var node = new Node(entity);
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
            node = new Node(entity);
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
                nodes[i] = new Node(entities[i]);
            return nodes;
        }
    }

    internal static void ApplySpawnOptions(Node node, SpawnOptions options)
    {
        if (options.WorldPose is { } pose)
            node.Transform3D.SetWorldPose(pose);

        if (options.Parent != null)
            node.Reparent(
                options.Parent,
                options.KeepWorldPose || options.WorldPose.HasValue
                    ? ReparentMode.KeepWorldPose
                    : ReparentMode.KeepLocalPose);
    }
}
