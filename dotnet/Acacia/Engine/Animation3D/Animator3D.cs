#nullable enable
using System.Numerics;
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// Controls skeletal 3D animation playback on an entity through a compiled
/// animation graph.
/// </summary>
public sealed partial class Animator3D : Component3D
{
    internal Animator3D(Entity entity)
    {
        Entity = entity;
        Transform3D = Transform3D.For(entity);
    }

    /// <summary>Return the entity's native Animator3D wrapper, throwing if absent.</summary>
    public static Animator3D Of(Entity entity) =>
        ComponentRegistry.TryGet<Animator3D>(entity, out var animator)
            ? animator!
            : throw new InvalidOperationException("Entity does not have an Animator3D component.");

    // -----------------------------------------------------------------------
    // Parameter API
    // -----------------------------------------------------------------------

    public void Set(AnimationFloat parameter, float value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        AnimationGuards.RequireFinite(value, nameof(value));
        SetFloat(parameter.Interned!, value);
    }

    public void Set(AnimationBool parameter, bool value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetBool(parameter.Interned!, value);
    }

    public void Set(AnimationInt parameter, int value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetInt(parameter.Interned!, value);
    }

    public void Set(AnimationVector3 parameter, Vector3 value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        AnimationGuards.RequireFinite(value, nameof(value));
        SetVector3(parameter.Interned!, value);
    }

    public void Trigger(AnimationTrigger parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetTrigger(parameter.Interned!);
    }

    public float Get(AnimationFloat parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetFloat(parameter.Interned!);
    }

    public bool Get(AnimationBool parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetBool(parameter.Interned!);
    }

    public int Get(AnimationInt parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetInt(parameter.Interned!);
    }

    public Vector3 Get(AnimationVector3 parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetVector3(parameter.Interned!);
    }

    /// <summary>
    /// Set a float parameter by name, for the timeline override binder, which has only the parameter
    /// names of the authored asset.
    /// </summary>
    internal void SetFloatByName(string name, float value) => SetFloat(AnimationParameterName.Of(name), value);

    /// <summary>Read a float parameter by name, for the timeline override binder's snapshot and restore.</summary>
    internal float GetFloatByName(string name) => GetFloat(AnimationParameterName.Of(name));

    private static readonly Func<string, uint> InternName = InternParameterName;

    private static uint InternParameterName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            uint raw;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_animation_intern_parameter_name((nint)ptr, bytes.Length, (nint)(&raw)),
                    "Animation parameter name interning failed"
                );
            }
            return raw;
        }
    }

    private void SetFloat(AnimationParameterName parameter, float value)
    {
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_set_float(Entity, parameter.Raw(InternName), value),
            "Animation float parameter write failed"
        );
    }

    private void SetBool(AnimationParameterName parameter, bool value)
    {
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_set_bool(Entity, parameter.Raw(InternName), value ? (byte)1 : (byte)0),
            "Animation bool parameter write failed"
        );
    }

    private void SetInt(AnimationParameterName parameter, int value)
    {
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_set_int(Entity, parameter.Raw(InternName), value),
            "Animation int parameter write failed"
        );
    }

    private void SetTrigger(AnimationParameterName parameter)
    {
        ThrowIfFailed(
            NativeMethods.acacia_animator3d_set_trigger(Entity, parameter.Raw(InternName)),
            "Animation trigger parameter write failed"
        );
    }

    private void SetVector3(AnimationParameterName parameter, Vector3 value)
    {
        unsafe
        {
            var v = new Vec3
            {
                X = value.X,
                Y = value.Y,
                Z = value.Z,
            };
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_vec3(Entity, parameter.Raw(InternName), (nint)(&v)),
                "Animation vector parameter write failed"
            );
        }
    }

    private float GetFloat(AnimationParameterName parameter)
    {
        unsafe
        {
            float result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_get_float(Entity, parameter.Raw(InternName), (nint)(&result)),
                "Animation float parameter read failed"
            );
            AnimationGuards.RequireFinite(result, nameof(GetFloat));
            return result;
        }
    }

    private bool GetBool(AnimationParameterName parameter)
    {
        unsafe
        {
            byte result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_get_bool(Entity, parameter.Raw(InternName), (nint)(&result)),
                "Animation bool parameter read failed"
            );
            return ReadBoolByte(result, nameof(GetBool));
        }
    }

    private int GetInt(AnimationParameterName parameter)
    {
        unsafe
        {
            int result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_get_int(Entity, parameter.Raw(InternName), (nint)(&result)),
                "Animation int parameter read failed"
            );
            return result;
        }
    }

    private Vector3 GetVector3(AnimationParameterName parameter)
    {
        unsafe
        {
            Vec3 result;
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_get_vec3(Entity, parameter.Raw(InternName), (nint)(&result)),
                "Animation vector parameter read failed"
            );
            var value = new Vector3(result.X, result.Y, result.Z);
            AnimationGuards.RequireFinite(value, nameof(GetVector3));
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
                    NativeMethods.acacia_animator3d_get_speed(Entity, (nint)(&result)),
                    "Animation speed read failed"
                );
                AnimationGuards.RequireFinite(result, nameof(Speed));
                return result;
            }
        }
        set
        {
            AnimationGuards.RequireFinite(value, nameof(value));
            ThrowIfFailed(NativeMethods.acacia_animator3d_set_speed(Entity, value), "Animation speed write failed");
        }
    }

    public RootMotionMode RootMotionMode
    {
        get
        {
            unsafe
            {
                byte result;
                ThrowIfFailed(
                    NativeMethods.acacia_animator3d_get_root_motion_mode(Entity, (nint)(&result)),
                    "Root motion mode read failed"
                );
                var mode = (RootMotionMode)result;
                EnumGuards.ThrowIfUndefined(mode, nameof(RootMotionMode));
                return mode;
            }
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_animator3d_set_root_motion_mode(Entity, (byte)value),
                "Root motion mode write failed"
            );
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
                    NativeMethods.acacia_animator3d_get_root_motion_delta(Entity, (nint)(&delta)),
                    "Root motion delta read failed"
                );
                var value = new Vector3(delta.TranslationX, delta.TranslationY, delta.TranslationZ);
                AnimationGuards.RequireFinite(value, nameof(DeltaPosition));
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
                    NativeMethods.acacia_animator3d_get_root_motion_delta(Entity, (nint)(&delta)),
                    "Root motion delta read failed"
                );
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
                    NativeMethods.acacia_animator3d_is_tag_active(Entity, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation tag query failed"
                );
            }
            return ReadBoolByte(result, nameof(IsTagActive));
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
                    NativeMethods.acacia_skeleton3d_bone_count(Entity, (nint)(&result)),
                    "Skeleton bone count read failed"
                );
                if (result > int.MaxValue)
                    throw new InvalidOperationException($"Skeleton bone count {result} exceeds Int32 range.");
                return (int)result;
            }
        }
    }

    /// <summary>Resolve a bone by name. Returns false only when the loaded skeleton has no such bone.</summary>
    public bool TryGetBoneIndex(string name, out BoneIndex bone)
    {
        RequireName(name, nameof(name));
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            int result;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_skeleton3d_get_bone_index(Entity, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Skeleton bone index read failed"
                );
            }
            return BoneIndex.TryFromNative(result, out bone);
        }
    }

    private static void RequireParameter(string name, string argumentName)
    {
        if (string.IsNullOrWhiteSpace(name))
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
