#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

/// <summary>An immutable compiled 2D skeletal rig asset.</summary>
[AssetCatalogType("acacia.animation2d.skeleton2d")]
public sealed class Skeleton2DAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal Skeleton2DAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    /// <summary>Number of bones in this skeleton.</summary>
    public unsafe int BoneCount
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(Id.Value, new Span<byte>(idBytes, 16));
            uint count = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton2d_asset_bone_count((IntPtr)idBytes, (IntPtr)(&count)),
                "Skeleton2D asset bone count read failed"
            );
            if (count > int.MaxValue)
                throw new InvalidOperationException($"Skeleton2D bone count {count} exceeds Int32 range.");
            return (int)count;
        }
    }

    /// <summary>Number of slots in this skeleton.</summary>
    public unsafe int SlotCount
    {
        get
        {
            byte* idBytes = stackalloc byte[16];
            UuidConvert.ToBigEndian(Id.Value, new Span<byte>(idBytes, 16));
            uint count = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton2d_asset_slot_count((IntPtr)idBytes, (IntPtr)(&count)),
                "Skeleton2D asset slot count read failed"
            );
            if (count > int.MaxValue)
                throw new InvalidOperationException($"Skeleton2D slot count {count} exceeds Int32 range.");
            return (int)count;
        }
    }

    /// <summary>Look up a bone by name in this skeleton.</summary>
    public unsafe bool TryGetBoneIndex(string name, out BoneIndex bone) =>
        BoneIndex.TryFromNative(
            LookupIndex(name, nameof(name), "Skeleton2D asset bone index read failed", static (id, n, len, r) =>
                NativeMethods.acacia_skeleton2d_asset_get_bone_index(id, n, len, r)
            ),
            out bone
        );

    /// <summary>Look up a slot by name in this skeleton.</summary>
    public unsafe bool TryGetSlotIndex(string name, out SlotIndex slot) =>
        SlotIndex.TryFromNative(
            LookupIndex(name, nameof(name), "Skeleton2D asset slot index read failed", static (id, n, len, r) =>
                NativeMethods.acacia_skeleton2d_asset_get_slot_index(id, n, len, r)
            ),
            out slot
        );

    /// <summary>Look up an IK constraint by name in this skeleton.</summary>
    public unsafe bool TryGetIKConstraintIndex(string name, out IKConstraintIndex constraint) =>
        IKConstraintIndex.TryFromNative(
            LookupIndex(
                name,
                nameof(name),
                "Skeleton2D asset IK constraint index read failed",
                static (id, n, len, r) => NativeMethods.acacia_skeleton2d_asset_get_ik_constraint_index(id, n, len, r)
            ),
            out constraint
        );

    /// <summary>Look up a transform constraint by name in this skeleton.</summary>
    public unsafe bool TryGetTransformConstraintIndex(string name, out TransformConstraintIndex constraint) =>
        TransformConstraintIndex.TryFromNative(
            LookupIndex(
                name,
                nameof(name),
                "Skeleton2D asset transform constraint index read failed",
                static (id, n, len, r) =>
                    NativeMethods.acacia_skeleton2d_asset_get_transform_constraint_index(id, n, len, r)
            ),
            out constraint
        );

    /// <summary>Look up a path constraint by name in this skeleton.</summary>
    public unsafe bool TryGetPathConstraintIndex(string name, out PathConstraintIndex constraint) =>
        PathConstraintIndex.TryFromNative(
            LookupIndex(
                name,
                nameof(name),
                "Skeleton2D asset path constraint index read failed",
                static (id, n, len, r) => NativeMethods.acacia_skeleton2d_asset_get_path_constraint_index(id, n, len, r)
            ),
            out constraint
        );

    /// <summary>Look up a physics constraint by name in this skeleton.</summary>
    public unsafe bool TryGetPhysicsConstraintIndex(string name, out PhysicsConstraintIndex constraint) =>
        PhysicsConstraintIndex.TryFromNative(
            LookupIndex(
                name,
                nameof(name),
                "Skeleton2D asset physics constraint index read failed",
                static (id, n, len, r) =>
                    NativeMethods.acacia_skeleton2d_asset_get_physics_constraint_index(id, n, len, r)
            ),
            out constraint
        );

    /// <summary>Look up a named <see cref="AnimationClip2DAsset"/> sub-asset on this skeleton.</summary>
    public unsafe bool TryGetClip(string name, out AssetRef<AnimationClip2DAsset> clip)
    {
        if (
            TryLookupSubAsset(
                name,
                "Skeleton2D asset clip lookup failed",
                static (id, n, len, has, outId) =>
                    NativeMethods.acacia_skeleton2d_asset_get_clip(id, n, len, has, outId),
                out var guid
            )
        )
        {
            clip = AssetRef<AnimationClip2DAsset>.From(guid);
            return true;
        }
        clip = AssetRef<AnimationClip2DAsset>.Empty;
        return false;
    }

    /// <summary>Look up a named <see cref="Skin2DAsset"/> sub-asset on this skeleton.</summary>
    public unsafe bool TryGetSkin(string name, out AssetRef<Skin2DAsset> skin)
    {
        if (
            TryLookupSubAsset(
                name,
                "Skeleton2D asset skin lookup failed",
                static (id, n, len, has, outId) =>
                    NativeMethods.acacia_skeleton2d_asset_get_skin(id, n, len, has, outId),
                out var guid
            )
        )
        {
            skin = AssetRef<Skin2DAsset>.From(guid);
            return true;
        }
        skin = AssetRef<Skin2DAsset>.Empty;
        return false;
    }

    private unsafe int LookupIndex(
        string name,
        string paramName,
        string errorMessage,
        Func<IntPtr, IntPtr, int, IntPtr, StatusCode> reader
    )
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Name must not be empty.", paramName);
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(Id.Value, new Span<byte>(idBytes, 16));
        byte[] nameBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        int result = -1;
        fixed (byte* namePtr = nameBytes)
        {
            Animation2DInterop.ThrowIfFailed(
                reader((IntPtr)idBytes, (IntPtr)namePtr, nameBytes.Length, (IntPtr)(&result)),
                errorMessage
            );
        }
        return result;
    }

    private unsafe bool TryLookupSubAsset(
        string name,
        string errorMessage,
        Func<IntPtr, IntPtr, int, IntPtr, IntPtr, StatusCode> reader,
        out Guid result
    )
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Name must not be empty.", nameof(name));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(Id.Value, new Span<byte>(idBytes, 16));
        byte* outIdBytes = stackalloc byte[16];
        byte[] nameBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        byte has = 0;
        fixed (byte* namePtr = nameBytes)
        {
            Animation2DInterop.ThrowIfFailed(
                reader((IntPtr)idBytes, (IntPtr)namePtr, nameBytes.Length, (IntPtr)(&has), (IntPtr)outIdBytes),
                errorMessage
            );
        }
        if (Animation2DInterop.ReadBoolByte(has, nameof(TryLookupSubAsset)))
        {
            result = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(outIdBytes, 16));
            return true;
        }
        result = Guid.Empty;
        return false;
    }
}
