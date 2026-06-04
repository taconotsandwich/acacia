using System.Numerics;
using System.Threading;

namespace Acacia.Engine;

/// <summary>A loaded node asset. Loading does not create live nodes.</summary>
public sealed class NodeAsset : Asset, IDisposable
{
    private readonly bool _isEmptyAsset;
    private readonly bool _ownsHandle;
    private ulong _handle;
    private bool _disposed;

    internal NodeAsset(ulong handle)
        : this(AssetRef<NodeAsset>.Empty, handle, isEmptyAsset: false, ownsHandle: true)
    {
        _disposed = handle == 0;
    }

    private NodeAsset(AssetRef<NodeAsset> asset, ulong handle, bool isEmptyAsset, bool ownsHandle)
    {
        Ref = asset;
        Id = asset.Id;
        _handle = handle;
        _isEmptyAsset = isEmptyAsset;
        _ownsHandle = ownsHandle;
    }

    internal ulong Handle => _handle;

    /// <summary>The stable asset reference represented by this handle.</summary>
    public AssetRef<NodeAsset> Ref { get; }

    /// <summary>Whether this loaded asset handle has been disposed.</summary>
    public bool IsDisposed => _disposed;

    internal static unsafe NodeAsset Load(AssetRef<NodeAsset> asset, bool ownsHandle)
    {
        if (asset.IsEmpty)
            return new NodeAsset(asset, handle: 0, isEmptyAsset: true, ownsHandle: false);

        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(asset.Id.Value, id);
        ulong handle;
        handle = NativeMethods.acacia_node_asset_load_ref((IntPtr)id);
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Node asset load failed for '{asset}'"));
        return new NodeAsset(asset, handle, isEmptyAsset: false, ownsHandle);
    }

    public AssetState State => _handle == 0
        ? (_isEmptyAsset ? AssetState.Loaded : AssetState.Missing)
        : (AssetState)(byte)NativeMethods.acacia_handle_state(_handle);

    public float Progress => _handle == 0
        ? (_isEmptyAsset ? 1f : 0f)
        : NativeMethods.acacia_handle_progress(_handle);

    /// <summary>Spawn this loaded asset into the current world.</summary>
    public Node Spawn(SpawnOptions options = default)
    {
        EnsureNotDisposed();
        if (options.WorldPose is { } worldPose)
            RuntimeReferenceGuards.RequireNodePose(worldPose, nameof(options.WorldPose));
        options.Parent?.EnsureAlive();

        var node = _isEmptyAsset ? SpawnEmptyNode() : SpawnLoadedAsset(options.WorldPose);
        ApplySpawnOptions(node, options);
        return node;
    }

    /// <summary>Spawn this loaded asset on a later engine tick and return the spawned root.</summary>
    public AcaciaAwaitable<Node> SpawnAsync(
        SpawnOptions options = default,
        CancellationToken ct = default)
    {
        EnsureNotDisposed();
        options.Parent?.EnsureAlive();

        var continuation = new DeferredValueContinuation<Node>(() => Spawn(options));
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable<Node>(continuation);
    }

    /// <summary>Release the loaded asset handle. Existing spawned nodes remain alive.</summary>
    public void Dispose()
    {
        if (_disposed)
            return;

        if (_ownsHandle && _handle != 0)
            NativeMethods.acacia_node_asset_unload(_handle);

        _handle = 0;
        _disposed = true;
    }

    private Node SpawnLoadedAsset(NodePose? worldPose)
    {
        var pose = worldPose ?? NodePose.Identity;
        Entity entity = NativeMethods.acacia_node_asset_instantiate(_handle, ToFfiTransform(pose));
        if (entity.Bits == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Node asset spawn failed."));
        return new Node(entity);
    }

    private static Node SpawnEmptyNode()
    {
        var entity = NativeMethods.acacia_node_create();
        if (entity.Bits == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Empty node spawn failed."));
        return new Node(entity);
    }

    private static void ApplySpawnOptions(Node node, SpawnOptions options)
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

    private void EnsureNotDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NodeAsset));
    }

    private static FfiTransform3D ToFfiTransform(NodePose pose)
    {
        Vector3 position = pose.Position;
        Quaternion rotation = pose.Rotation;
        Vector3 scale = pose.Scale;
        return new FfiTransform3D
        {
            Position = new Vec3 { X = position.X, Y = position.Y, Z = position.Z },
            Rotation = new Quat { X = rotation.X, Y = rotation.Y, Z = rotation.Z, W = rotation.W },
            Scale = new Vec3 { X = scale.X, Y = scale.Y, Z = scale.Z },
        };
    }
}
