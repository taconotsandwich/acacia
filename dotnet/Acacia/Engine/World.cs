using System.Text;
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
        using var loaded = Assets.Load(asset);
        return loaded.Asset.Spawn(options);
    }

    /// <summary>Spawn a node asset with node overrides into the current world.</summary>
    public static Node Spawn(
        AssetRef<NodeAsset> asset,
        NodeOverrideSet overrides,
        SpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(overrides);
        using var loaded = Assets.Load(asset);
        return loaded.Asset.Spawn(overrides, options);
    }

    /// <summary>Spawn a node asset on a later engine tick and return the spawned root.</summary>
    public static AcaciaAwaitable<Node> SpawnAsync(
        AssetRef<NodeAsset> asset,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        options.Parent?.EnsureAlive();

        var continuation = new DeferredValueContinuation<Node>(() => Spawn(asset, options));
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable<Node>(continuation);
    }

    /// <summary>Spawn a node asset with node overrides on a later engine tick.</summary>
    public static AcaciaAwaitable<Node> SpawnAsync(
        AssetRef<NodeAsset> asset,
        NodeOverrideSet overrides,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(overrides);
        options.Parent?.EnsureAlive();

        var continuation = new DeferredValueContinuation<Node>(() => Spawn(asset, overrides, options));
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable<Node>(continuation);
    }

    /// <summary>Spawn a preloaded node asset into the current world.</summary>
    public static Node Spawn(NodeAsset asset, SpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(asset);
        return asset.Spawn(options);
    }

    /// <summary>Spawn a preloaded node asset with node overrides into the current world.</summary>
    public static Node Spawn(
        NodeAsset asset,
        NodeOverrideSet overrides,
        SpawnOptions options = default)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(overrides);
        return asset.Spawn(overrides, options);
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

    /// <summary>Spawn a preloaded node asset with node overrides on a later engine tick.</summary>
    public static AcaciaAwaitable<Node> SpawnAsync(
        NodeAsset asset,
        NodeOverrideSet overrides,
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(asset);
        ArgumentNullException.ThrowIfNull(overrides);
        return asset.SpawnAsync(overrides, options, ct);
    }

    /// <summary>Resolve a live node by stable id.</summary>
    public static unsafe bool TryGetNode(NodeId id, out Node? node)
    {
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
        if (string.IsNullOrWhiteSpace(path.Value))
            return null;

        Node? current = null;
        foreach (var segment in path.Value.Split('/', StringSplitOptions.RemoveEmptyEntries))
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
        unsafe
        {
            byte[] groupBytes = Encoding.UTF8.GetBytes(group);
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
}
