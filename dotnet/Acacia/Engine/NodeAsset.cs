using System.Numerics;
using System.Threading;

namespace Acacia.Engine;

/// <summary>A loaded node asset. Loading does not create live nodes.</summary>
public sealed class NodeAsset : Asset, IDisposable
{
    private readonly bool _ownsHandle;
    private ulong _handle;
    private bool _disposed;

    internal NodeAsset(ulong handle)
        : this(AssetRef<NodeAsset>.Empty, handle, ownsHandle: true)
    {
        _disposed = handle == 0;
    }

    private NodeAsset(AssetRef<NodeAsset> asset, ulong handle, bool ownsHandle)
    {
        Ref = asset;
        Id = asset.Id;
        _handle = handle;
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
            throw new ArgumentException("Node asset reference must not be empty.", nameof(asset));

        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(asset.Id.Value, id);
        ulong handle;
        handle = NativeMethods.acacia_node_asset_load_ref((IntPtr)id);
        if (handle == 0)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Node asset load failed for '{asset}'"));
        return new NodeAsset(asset, handle, ownsHandle);
    }

    public AssetState State => _handle == 0
        ? AssetState.Missing
        : AssetRuntimeGuards.RequireState(
            NativeMethods.acacia_handle_state(_handle),
            "native node asset handle state");

    public float Progress => _handle == 0
        ? 0f
        : AssetRuntimeGuards.RequireProgress(
            NativeMethods.acacia_handle_progress(_handle),
            "node asset load progress");

    /// <summary>Spawn this loaded asset into the current world.</summary>
    public Node Spawn(SpawnOptions options = default)
    {
        EnsureNotDisposed();
        if (options.WorldPose is { } worldPose)
            RuntimeReferenceGuards.RequireNodePose(worldPose, nameof(options.WorldPose));
        options.Parent?.EnsureAlive();

        var node = SpawnLoadedAsset(options.WorldPose);
        World.ApplySpawnOptions(node, options);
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
        // Root placement is a 3D-rooted-asset affordance. Only request it when the
        // caller supplied a WorldPose; otherwise pass no placement so a general- or
        // 2D-rooted asset spawns at its authored transforms instead of being
        // rejected. A WorldPose against a general/2D root surfaces the native
        // InvalidRootPlacement error rather than silently materializing identity.
        var pose = worldPose ?? NodePose.Identity;
        byte hasTransform = (byte)(worldPose.HasValue ? 1 : 0);
        Entity entity = NativeMethods.acacia_node_asset_instantiate(_handle, ToFfiTransform(pose), hasTransform);
        if (entity.Bits == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Node asset spawn failed."));
        return new Node(entity);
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
