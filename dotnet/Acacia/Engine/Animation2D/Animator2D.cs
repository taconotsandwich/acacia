#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

/// <summary>
/// Controls 2D skeletal animation playback, multi-track mixing, skins, overrides,
/// constraints, tags, checkpoints, and bone/slot queries on an entity.
/// </summary>
public sealed partial class Animator2D : Component2D
{
    internal Animator2D(Entity entity)
    {
        Entity = entity;
        Transform2D = Transform2D.For(entity);
    }

    /// <summary>Return the entity's native Animator2D wrapper, throwing if absent.</summary>
    public static Animator2D Of(Entity entity) =>
        ComponentRegistry.TryGet<Animator2D>(entity, out var animator)
            ? animator!
            : throw new InvalidOperationException("Entity does not have an Animator2D component.");

    /// <summary>Bind a <see cref="Skeleton2DAsset"/> to this animator.</summary>
    public unsafe void SetSkeleton(AssetRef<Skeleton2DAsset> skeleton)
    {
        if (skeleton.IsEmpty)
            throw new ArgumentException("Skeleton reference must not be empty.", nameof(skeleton));
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(skeleton.Id.Value, new Span<byte>(idBytes, 16));
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_skeleton(Entity, (IntPtr)idBytes),
            "Animator2D skeleton write failed"
        );
    }

    /// <summary>Bind a <see cref="Skin2DAsset"/> to this animator, or clear it when null or empty.</summary>
    public unsafe void SetSkin(AssetRef<Skin2DAsset>? skin)
    {
        byte* idBytes = stackalloc byte[16];
        byte hasSkin = 0;
        if (skin is { IsEmpty: false } value)
        {
            hasSkin = 1;
            UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(idBytes, 16));
        }
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_skin(Entity, hasSkin, (IntPtr)idBytes),
            "Animator2D skin write failed"
        );
    }

    /// <summary>
    /// Bind a runtime composite <see cref="RuntimeSkin2D"/> (or clear it when null).
    /// A bound skin stays alive if its managed <see cref="RuntimeSkin2D"/> wrapper is
    /// garbage-collected, whereas an explicit <see cref="RuntimeSkin2D.Dispose"/>
    /// releases it immediately.
    /// </summary>
    public void SetRuntimeSkin(RuntimeSkin2D? skin)
    {
        ulong handle = skin is null ? 0UL : skin.Handle;
        StatusCode status = NativeMethods.acacia_animator2d_set_runtime_skin(Entity, handle);
        GC.KeepAlive(skin);
        Animation2DInterop.ThrowIfFailed(status, "Animator2D runtime skin write failed");
    }

    /// <summary>Clear both the authored <see cref="Skin2DAsset"/> and any <see cref="RuntimeSkin2D"/>.</summary>
    public void ClearSkin() =>
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_animator2d_clear_skin(Entity),
            "Animator2D clear skin failed"
        );

    /// <summary>
    /// Bind the default auto-play <see cref="AnimationClip2DAsset"/>, or clear it when null or empty.
    /// </summary>
    public unsafe void SetClip(AssetRef<AnimationClip2DAsset>? clip)
    {
        byte* idBytes = stackalloc byte[16];
        byte hasClip = 0;
        if (clip is { IsEmpty: false } value)
        {
            hasClip = 1;
            UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(idBytes, 16));
        }
        Animation2DInterop.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_clip(Entity, hasClip, (IntPtr)idBytes),
            "Animator2D clip write failed"
        );
    }

    /// <summary>Whether the default clip starts automatically on track 0.</summary>
    public unsafe bool AutoPlay
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_get_auto_play(Entity, (IntPtr)(&raw)),
                "Animator2D auto play read failed"
            );
            return Animation2DInterop.ReadBoolByte(raw, nameof(AutoPlay));
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_auto_play(Entity, value ? (byte)1 : (byte)0),
                "Animator2D auto play write failed"
            );
    }

    /// <summary>Non-negative finite playback speed multiplier.</summary>
    public unsafe float Speed
    {
        get
        {
            float value = 0f;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_get_speed(Entity, (IntPtr)(&value)),
                "Animator2D speed read failed"
            );
            AnimationGuards.RequireFinite(value, nameof(Speed));
            return value;
        }
        set
        {
            AnimationGuards.RequireFinite(value, nameof(value));
            AnimationGuards.RequireNonNegative(value, nameof(value));
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_speed(Entity, value),
                "Animator2D speed write failed"
            );
        }
    }

    /// <summary>Whether this animator evaluates on variable frames or fixed physics steps.</summary>
    public unsafe AnimationUpdateMode UpdateMode
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_get_update_mode(Entity, (IntPtr)(&raw)),
                "Animator2D update mode read failed"
            );
            var mode = (AnimationUpdateMode)raw;
            EnumGuards.ThrowIfUndefined(mode, nameof(UpdateMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_update_mode(Entity, (byte)value),
                "Animator2D update mode write failed"
            );
        }
    }

    /// <summary>Clock domain name driving this animator (<c>"game"</c> by default).</summary>
    public unsafe string Clock
    {
        get =>
            ClockNameCodec.ReadClockName(
                (ptr, cap, len) => NativeMethods.acacia_animator2d_get_clock(Entity, ptr, cap, len),
                status => Animation2DInterop.ThrowIfFailed(status, "Animator2D clock read failed")
            );
        set =>
            ClockNameCodec.WriteClockName(
                value,
                allowEmpty: false,
                (ptr, len) => NativeMethods.acacia_animator2d_set_clock(Entity, ptr, len),
                status => Animation2DInterop.ThrowIfFailed(status, "Animator2D clock write failed")
            );
    }

    /// <summary>Horizontal skeleton mirror flag.</summary>
    public unsafe bool FlipX
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_get_flip_x(Entity, (IntPtr)(&raw)),
                "Animator2D flip X read failed"
            );
            return Animation2DInterop.ReadBoolByte(raw, nameof(FlipX));
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_flip_x(Entity, value ? (byte)1 : (byte)0),
                "Animator2D flip X write failed"
            );
    }

    /// <summary>Vertical skeleton mirror flag.</summary>
    public unsafe bool FlipY
    {
        get
        {
            byte raw = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_get_flip_y(Entity, (IntPtr)(&raw)),
                "Animator2D flip Y read failed"
            );
            return Animation2DInterop.ReadBoolByte(raw, nameof(FlipY));
        }
        set =>
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_set_flip_y(Entity, value ? (byte)1 : (byte)0),
                "Animator2D flip Y write failed"
            );
    }

    /// <summary>Returns true if the animation tag is currently active on any track.</summary>
    public bool IsTagActive(AnimationTag tag)
    {
        if (string.IsNullOrWhiteSpace(tag.Name))
            throw new ArgumentException("Tag name must not be empty.", nameof(tag));
        return IsTagActiveByName(tag.Name);
    }

    internal unsafe bool IsTagActiveByName(string tagName)
    {
        if (string.IsNullOrWhiteSpace(tagName))
            throw new ArgumentException("Tag name must not be empty.", nameof(tagName));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(tagName);
        byte result = 0;
        fixed (byte* ptr = bytes)
        {
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_animator2d_is_tag_active(Entity, (IntPtr)ptr, bytes.Length, (IntPtr)(&result)),
                "Animator2D tag query failed"
            );
        }
        return Animation2DInterop.ReadBoolByte(result, nameof(IsTagActive));
    }

    /// <summary>Queue an owned checkpoint captured at the end of this update.</summary>
    public unsafe AnimationCheckpoint CaptureCheckpoint()
    {
        ulong handle = 0;
        AnimationGuards.CheckStatus(NativeMethods.acacia_animator2d_capture_checkpoint(Entity, (nint)(&handle)));
        return new AnimationCheckpoint(handle);
    }

    /// <summary>Number of bones in the entity's loaded <see cref="Skeleton2DAsset"/>.</summary>
    public unsafe int BoneCount
    {
        get
        {
            uint result = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton2d_bone_count(Entity, (IntPtr)(&result)),
                "Skeleton2D bone count read failed"
            );
            if (result > int.MaxValue)
                throw new InvalidOperationException($"Skeleton2D bone count {result} exceeds Int32 range.");
            return (int)result;
        }
    }

    /// <summary>Resolve a bone by name in the loaded <see cref="Skeleton2DAsset"/>.</summary>
    public unsafe bool TryGetBoneIndex(string name, out BoneIndex bone)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Bone name must not be empty.", nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        int result = -1;
        fixed (byte* ptr = bytes)
        {
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton2d_get_bone_index(Entity, (IntPtr)ptr, bytes.Length, (IntPtr)(&result)),
                "Skeleton2D bone index read failed"
            );
        }
        return BoneIndex.TryFromNative(result, out bone);
    }

    /// <summary>Number of slots in the entity's loaded <see cref="Skeleton2DAsset"/>.</summary>
    public unsafe int SlotCount
    {
        get
        {
            uint result = 0;
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton2d_slot_count(Entity, (IntPtr)(&result)),
                "Skeleton2D slot count read failed"
            );
            if (result > int.MaxValue)
                throw new InvalidOperationException($"Skeleton2D slot count {result} exceeds Int32 range.");
            return (int)result;
        }
    }

    /// <summary>Resolve a slot by name in the loaded <see cref="Skeleton2DAsset"/>.</summary>
    public unsafe bool TryGetSlotIndex(string name, out SlotIndex slot)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Slot name must not be empty.", nameof(name));
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        int result = -1;
        fixed (byte* ptr = bytes)
        {
            Animation2DInterop.ThrowIfFailed(
                NativeMethods.acacia_skeleton2d_get_slot_index(Entity, (IntPtr)ptr, bytes.Length, (IntPtr)(&result)),
                "Skeleton2D slot index read failed"
            );
        }
        return SlotIndex.TryFromNative(result, out slot);
    }

    private static void RequireUnitWeight(float value, string argumentName)
    {
        AnimationGuards.RequireFinite(value, argumentName);
        if (value < 0f || value > 1f)
            throw new ArgumentOutOfRangeException(argumentName, value, $"{argumentName} must be within [0, 1].");
    }

    private static void RequireFade(AnimationFade fade, string argumentName)
    {
        AnimationGuards.RequireFinite(fade.Seconds, argumentName);
        AnimationGuards.RequireNonNegative(fade.Seconds, argumentName);
        if (!fade.Curve.IsValid)
            throw new ArgumentOutOfRangeException(
                argumentName,
                fade.Curve,
                $"{argumentName} contains invalid Ease parameters."
            );
    }
}
