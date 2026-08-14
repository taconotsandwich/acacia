#nullable enable
using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Animation3D;

/// <summary>FFI-safe montage handle matching Rust FfiMontageHandle layout.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiMontageHandle
{
    public ulong Id;
}

/// <summary>FFI-safe root motion delta matching Rust FfiRootMotionDelta layout.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiRootMotionDelta
{
    public float TranslationX, TranslationY, TranslationZ;
    public float RotationX, RotationY, RotationZ, RotationW;
}

/// <summary>
/// Controls skeletal 3D animation playback on an entity through a compiled
/// animation graph.
/// </summary>
public sealed partial class Animator3D : Component3D
{
    internal Animator3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

    /// <summary>Return the entity's native Animator3D wrapper, throwing if absent.</summary>
    public static Animator3D Of(EntityRef entity) =>
        ComponentRegistry.TryGet<Animator3D>(entity.Inner, out var animator)
            ? animator!
            : throw new InvalidOperationException("Entity does not have an Animator3D component.");

    // -----------------------------------------------------------------------
    // Parameter API
    // -----------------------------------------------------------------------

    public void Set(AnimationFloat parameter, float value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        RequireFinite(value, nameof(value));
        SetFloatByName(parameter.Name, value);
    }

    public void Set(AnimationBool parameter, bool value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetBoolByName(parameter.Name, value);
    }

    public void Set(AnimationInt parameter, int value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetIntByName(parameter.Name, value);
    }

    public void Set(AnimationVector3 parameter, Vector3 value)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        RequireFinite(value, nameof(value));
        SetVector3ByName(parameter.Name, value);
    }

    public void Trigger(AnimationTrigger parameter)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        SetTriggerByName(parameter.Name);
    }

    public float Get(AnimationFloat parameter)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        return GetFloatByName(parameter.Name);
    }

    public bool Get(AnimationBool parameter)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        return GetBoolByName(parameter.Name);
    }

    public int Get(AnimationInt parameter)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        return GetIntByName(parameter.Name);
    }

    public Vector3 Get(AnimationVector3 parameter)
    {
        RequireParameter(parameter.Id, parameter.Name, nameof(parameter));
        return GetVector3ByName(parameter.Name);
    }

    /// <summary>
    /// Set a float parameter by name. Used internally by the Set(AnimationFloat, float) overload
    /// and by the timeline override binder (which only has parameter names available from the
    /// authored asset).
    /// </summary>
    internal void SetFloatByName(string name, float value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_float(Entity.Inner, (nint)ptr, bytes.Length, value),
                    "Animation float parameter write failed");
            }
        }
    }

    private void SetBoolByName(string name, bool value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_bool(Entity.Inner, (nint)ptr, bytes.Length, value ? (byte)1 : (byte)0),
                    "Animation bool parameter write failed");
            }
        }
    }

    private void SetIntByName(string name, int value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_int(Entity.Inner, (nint)ptr, bytes.Length, value),
                    "Animation int parameter write failed");
            }
        }
    }

    private void SetTriggerByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_trigger(Entity.Inner, (nint)ptr, bytes.Length),
                    "Animation trigger parameter write failed");
            }
        }
    }

    private void SetVector3ByName(string name, Vector3 value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            var v = new Vec3 { X = value.X, Y = value.Y, Z = value.Z };
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_set_vec3(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&v)),
                    "Animation vector parameter write failed");
            }
        }
    }

    /// <summary>
    /// Read a float parameter by name. Used internally by the Get(AnimationFloat) overload and
    /// by the timeline override binder for snapshot/restore.
    /// </summary>
    internal float GetFloatByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            float result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_float(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation float parameter read failed");
            }
            RequireFinite(result, nameof(GetFloatByName));
            return result;
        }
    }

    private bool GetBoolByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_bool(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation bool parameter read failed");
            }
            return ReadBoolByte(result, nameof(GetBoolByName));
        }
    }

    private int GetIntByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            int result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_int(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation int parameter read failed");
            }
            return result;
        }
    }

    private Vector3 GetVector3ByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            Vec3 result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_vec3(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation vector parameter read failed");
            }
            var value = new Vector3(result.X, result.Y, result.Z);
            RequireFinite(value, nameof(GetVector3ByName));
            return value;
        }
    }

    // -----------------------------------------------------------------------
    // Properties
    // -----------------------------------------------------------------------

    public float Speed
    {
        get
        {
            unsafe
            {
                float result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_speed(Entity.Inner, (nint)(&result)),
                    "Animation speed read failed");
                RequireFinite(result, nameof(Speed));
                return result;
            }
        }
        set
        {
            RequireFinite(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_speed(Entity.Inner, value),
                "Animation speed write failed");
        }
    }

    public override bool Enabled
    {
        get
        {
            unsafe
            {
                byte result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_enabled(Entity.Inner, (nint)(&result)),
                    "Animation enabled read failed");
                return ReadBoolByte(result, nameof(Enabled));
            }
        }
        set => ThrowIfFailed(
            NativeMethods.acacia_animator3d_set_enabled(Entity.Inner, value ? (byte)1 : (byte)0),
            "Animation enabled write failed");
    }

    public RootMotionMode RootMotionMode
    {
        get
        {
            unsafe
            {
                byte result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_root_motion_mode(Entity.Inner, (nint)(&result)),
                    "Root motion mode read failed");
                var mode = (RootMotionMode)result;
                EnumGuards.ThrowIfUndefined(mode, nameof(RootMotionMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_root_motion_mode(Entity.Inner, (byte)value),
                "Root motion mode write failed");
        }
    }

    // -----------------------------------------------------------------------
    // Root motion
    // -----------------------------------------------------------------------

    /// <summary>Root motion translation delta for the current frame.</summary>
    public Vector3 DeltaPosition
    {
        get
        {
            unsafe
            {
                FfiRootMotionDelta delta;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_root_motion_delta(Entity.Inner, (nint)(&delta)),
                    "Root motion delta read failed");
                var value = new Vector3(delta.TranslationX, delta.TranslationY, delta.TranslationZ);
                RequireFinite(value, nameof(DeltaPosition));
                return value;
            }
        }
    }

    /// <summary>Root motion rotation delta for the current frame.</summary>
    public Quaternion DeltaRotation
    {
        get
        {
            unsafe
            {
                FfiRootMotionDelta delta;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_root_motion_delta(Entity.Inner, (nint)(&delta)),
                    "Root motion delta read failed");
                var value = new Quaternion(delta.RotationX, delta.RotationY, delta.RotationZ, delta.RotationW);
                RuntimeReferenceGuards.RequireFinite(value, nameof(DeltaRotation));
                return value;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Tag queries
    // -----------------------------------------------------------------------

    /// <summary>Returns true if the animation tag is currently active.</summary>
    public bool IsTagActive(AnimationTag tag)
    {
        RequireName(tag.Name, nameof(tag));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(tag.Name);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_is_tag_active(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation tag query failed");
            }
            return ReadBoolByte(result, nameof(IsTagActive));
        }
    }

    // -----------------------------------------------------------------------
    // Montage control
    // -----------------------------------------------------------------------

    /// <summary>
    /// Play a montage on this animator. The montage asset must already be loaded.
    /// </summary>
    /// <param name="montage">Loaded montage asset.</param>
    /// <param name="speed">Playback speed multiplier.</param>
    /// <returns>A handle to the active montage playback.</returns>
    public MontageHandle PlayMontage(AssetHandle<MontageAsset> montage, float speed = 1f)
    {
        ArgumentNullException.ThrowIfNull(montage);
        RequireFinite(speed, nameof(speed));
        var handle = montage.Handle;
        if (handle == 0)
            throw new InvalidOperationException($"Montage asset '{montage.Ref}' is not loaded.");

        unsafe
        {
            FfiMontageHandle result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_play_montage(Entity.Inner, handle, speed, (nint)(&result)),
                "Montage play failed");
            var montageHandle = new MontageHandle(result.Id);
            if (!montageHandle.IsValid)
                throw new InvalidOperationException("Montage play returned an invalid handle.");
            return montageHandle;
        }
    }

    /// <summary>Stop a playing montage, initiating its blend-out phase.</summary>
    public void StopMontage(MontageHandle handle)
    {
        RequireHandle(handle, nameof(handle));
        var ffi = new FfiMontageHandle { Id = handle._id };
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_stop_montage(Entity.Inner, ffi),
            "Montage stop failed");
    }

    /// <summary>Check if a montage is active on the given slot.</summary>
    public bool IsMontageActive(AnimationSlot slot)
    {
        RequireSlot(slot, nameof(slot));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(slot.Name);
        unsafe
        {
            byte result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_is_montage_active(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Montage active query failed");
            }
            return ReadBoolByte(result, nameof(IsMontageActive));
        }
    }

    /// <summary>Jump to a named section within an active montage.</summary>
    public void JumpToMontageSection(MontageHandle handle, MontageSection section)
    {
        RequireHandle(handle, nameof(handle));
        RequireName(section.Name, nameof(section));
        var ffi = new FfiMontageHandle { Id = handle._id };
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(section.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_montage_jump(Entity.Inner, ffi, (nint)ptr, bytes.Length),
                    "Montage section jump failed");
            }
        }
    }

    // -----------------------------------------------------------------------
    // Skeleton queries
    // -----------------------------------------------------------------------

    /// <summary>Get the number of bones in the entity's skeleton.</summary>
    public int BoneCount
    {
        get
        {
            unsafe
            {
                uint result;
                ThrowIfFailed(
                    NativeMethods.acacia_skeleton_bone_count(Entity.Inner, (nint)(&result)),
                    "Skeleton bone count read failed");
                if (result > int.MaxValue)
                    throw new InvalidOperationException($"Skeleton bone count {result} exceeds Int32 range.");
                return (int)result;
            }
        }
    }

    /// <summary>Get the index of a bone by name. Returns -1 if not found.</summary>
    public int GetBoneIndex(string name)
    {
        RequireName(name, nameof(name));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            int result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_skeleton_get_bone_index(Entity.Inner, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Skeleton bone index read failed");
            }
            if (result < -1)
                throw new InvalidOperationException($"Skeleton bone index returned invalid value {result}.");
            return result;
        }
    }

    private static void RequireParameter(AnimationParameterId id, string name, string argumentName)
    {
        if (id.IsEmpty || string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Animation parameter handle is empty.", argumentName);
    }

    private static void RequireName(string name, string argumentName)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Name must not be empty.", argumentName);
    }

    private static void RequireSlot(AnimationSlot slot, string argumentName)
    {
        if (slot.Id.IsEmpty || string.IsNullOrWhiteSpace(slot.Name))
            throw new ArgumentException("Animation slot handle is empty.", argumentName);
    }

    private static void RequireHandle(MontageHandle handle, string argumentName)
    {
        if (!handle.IsValid)
            throw new ArgumentException("Montage handle is invalid.", argumentName);
    }

    private static void RequireFinite(float value, string argumentName)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(argumentName, value, "Value must be finite.");
    }

    private static void RequireFinite(Vector3 value, string argumentName)
    {
        if (!float.IsFinite(value.X) || !float.IsFinite(value.Y) || !float.IsFinite(value.Z))
            throw new ArgumentOutOfRangeException(argumentName, value, "Vector components must be finite.");
    }

    private static bool ReadBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }
}
