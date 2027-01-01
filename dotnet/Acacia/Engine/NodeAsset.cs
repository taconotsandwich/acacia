using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>A loaded node asset. Loading does not create live nodes.</summary>
[AssetCatalogType("acacia.node.nodeasset")]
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
        AssetRef = asset;
        Id = asset.Id;
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    internal ulong Handle => _handle;

    /// <summary>The stable asset reference represented by this handle.</summary>
    public AssetRef<NodeAsset> AssetRef { get; }

    /// <summary>Whether this loaded asset handle has been disposed.</summary>
    public bool IsDisposed => _disposed;

    internal static unsafe NodeAsset Load(AssetRef<NodeAsset> asset, bool ownsHandle)
    {
        if (asset.IsEmpty)
            throw new ArgumentException("Node asset reference must not be empty.", nameof(asset));

        byte* id = stackalloc byte[16];
        UuidConvert.ToBigEndian(asset.Id.Value, new Span<byte>(id, 16));
        ulong handle;
        handle = NativeMethods.acacia_node_asset_load_ref((IntPtr)id);
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe($"Node asset load failed for '{asset}'"));
        return new NodeAsset(asset, handle, ownsHandle);
    }

    internal static bool TryGetLoaded(
        AssetRef<NodeAsset> asset,
        bool ownsHandle,
        [System.Diagnostics.CodeAnalysis.NotNullWhen(true)] out NodeAsset? nodeAsset
    )
    {
        nodeAsset = null;
        if (asset.IsEmpty)
            return false;

        if (!Assets.TryGetLoadedNativeHandle(asset.Id, "acacia.node.nodeasset", out ulong handle))
            return false;

        nodeAsset = new NodeAsset(asset, handle, ownsHandle);
        return true;
    }

    public AssetState State =>
        _handle == 0
            ? AssetState.Missing
            : AssetRuntimeGuards.RequireState(
                NativeMethods.acacia_asset_handle_state(_handle),
                "native node asset handle state"
            );

    public float Progress =>
        _handle == 0
            ? 0f
            : AssetRuntimeGuards.RequireProgress(
                NativeMethods.acacia_asset_handle_progress(_handle),
                "node asset load progress"
            );

    /// <summary>Spawn this loaded asset into the current world.</summary>
    /// <remarks>
    /// Inside a script callback the spawned node is pending until the callback's changes
    /// apply: writes to it queue behind the spawn, reads see it unspawned, and
    /// <see cref="Node.NodeId"/> and <see cref="Node.Clone"/> throw until then.
    /// </remarks>
    public Node Spawn(SpawnOptions options = default)
    {
        EnsureNotDisposed();
        var rootDimension = GetRootDimension();
        options.ValidatePlacementForRoot(rootDimension, nameof(options));
        options.Parent?.EnsureAlive();

        return SpawnLoadedAsset(options);
    }

    /// <summary>Spawn this loaded asset on a later engine tick and return the spawned root.</summary>
    /// <remarks>
    /// The spawn runs inside a script callback on that tick, so the returned node can be
    /// pending too until the callback's changes apply: writes to it queue behind the
    /// spawn, reads see it unspawned, and <see cref="Node.NodeId"/> and <see cref="Node.Clone"/>
    /// throw until then.
    /// </remarks>
    public AcaciaAwaitable<Node> SpawnAsync(SpawnOptions options = default, CancellationToken ct = default)
    {
        EnsureNotDisposed();
        options.Parent?.EnsureAlive();

        var continuation = new DeferredValueContinuation<Node>(() => Spawn(options));
        ContinuationScheduler.Add(continuation.CreatePending(ct));
        return new AcaciaAwaitable<Node>(continuation);
    }

    /// <summary>
    /// Release the loaded asset handle. Existing spawned nodes remain alive, and a spawn
    /// still pending in the current script callback still applies.
    /// </summary>
    public void Dispose()
    {
        if (_disposed)
            return;

        if (_ownsHandle && _handle != 0)
            NativeMethods.acacia_node_asset_unload(_handle);

        _handle = 0;
        _disposed = true;
    }

    private Node SpawnLoadedAsset(SpawnOptions options)
    {
        var nativeOptions = new FfiNodeSpawnOptions
        {
            Parent = options.Parent?.Inner ?? default,
            KeepWorldPose = options.KeepWorldPose ? (byte)1 : (byte)0,
        };
        if (options.Pose2D is { } pose2D)
        {
            nativeOptions.Placement = 1;
            nativeOptions.Pose2d = new FfiTransform2D
            {
                Position = new Vec2 { X = pose2D.Position.X, Y = pose2D.Position.Y },
                Rotation = pose2D.Rotation * (MathF.PI / 180f),
                Scale = new Vec2 { X = pose2D.Scale.X, Y = pose2D.Scale.Y },
            };
        }
        else if (options.Pose3D is { } pose3D)
        {
            nativeOptions.Placement = 2;
            nativeOptions.Pose3d = ToFfiTransform(pose3D);
        }
        Entity entity = NativeMethods.acacia_node_asset_instantiate(_handle, nativeOptions);
        if (entity.Bits == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Node asset spawn failed."));
        return Node.FromEntity(entity);
    }

    private void EnsureNotDisposed()
    {
        if (_disposed)
            throw new ObjectDisposedException(nameof(NodeAsset));
    }

    private unsafe NodeDimension GetRootDimension()
    {
        byte dimension;
        var status = NativeMethods.acacia_node_asset_root_dimension(_handle, (IntPtr)(&dimension));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Node asset root dimension failed", status));

        var nodeDimension = (NodeDimension)dimension;
        if (!EnumGuards.IsDefined(nodeDimension))
            throw new InvalidOperationException(
                $"Native node asset root dimension returned invalid value {dimension}."
            );
        return nodeDimension;
    }

    private static FfiTransform3D ToFfiTransform(NodePose3D pose)
    {
        System.Numerics.Vector3 position = pose.Position;
        System.Numerics.Quaternion rotation = pose.Rotation;
        System.Numerics.Vector3 scale = pose.Scale;
        return new FfiTransform3D
        {
            Position = new Vec3
            {
                X = position.X,
                Y = position.Y,
                Z = position.Z,
            },
            Rotation = new Quat
            {
                X = rotation.X,
                Y = rotation.Y,
                Z = rotation.Z,
                W = rotation.W,
            },
            Scale = new Vec3
            {
                X = scale.X,
                Y = scale.Y,
                Z = scale.Z,
            },
        };
    }
}
