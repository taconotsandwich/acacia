#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Animation2D;

public sealed partial class Animator2D
{
    /// <summary>
    /// 2D animation graph bound to this animator. Setting it rebinds the animator
    /// and resets runtime graph state so the new graph starts from its defaults.
    /// </summary>
    public AssetRef<AnimationGraph2DAsset> GraphInstance
    {
        get
        {
            unsafe
            {
                byte* idBytes = stackalloc byte[16];
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_graph(Entity, (IntPtr)idBytes),
                    "Animator2D graph read failed"
                );
                Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16));
                return id == Guid.Empty
                    ? AssetRef<AnimationGraph2DAsset>.Empty
                    : AssetRef<AnimationGraph2DAsset>.From(id);
            }
        }
        set
        {
            if (value.IsEmpty)
                throw new ArgumentException("Animation graph reference must not be empty.", nameof(value));
            unsafe
            {
                byte* idBytes = stackalloc byte[16];
                UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(idBytes, 16));
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_graph(Entity, (IntPtr)idBytes),
                    "Animator2D graph write failed"
                );
            }
        }
    }

    /// <summary>Set a float parameter on the bound 2D animation graph.</summary>
    public void Set(AnimationFloat parameter, float value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        AnimationGuards.RequireFinite(value, nameof(value));
        SetFloatByName(parameter.Name, value);
    }

    /// <summary>Set a bool parameter on the bound 2D animation graph.</summary>
    public void Set(AnimationBool parameter, bool value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetBoolByName(parameter.Name, value);
    }

    /// <summary>Set an int parameter on the bound 2D animation graph.</summary>
    public void Set(AnimationInt parameter, int value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetIntByName(parameter.Name, value);
    }

    /// <summary>Fire a trigger parameter on the bound 2D animation graph.</summary>
    public void Trigger(AnimationTrigger parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetTriggerByName(parameter.Name);
    }

    /// <summary>Read a float parameter on the bound 2D animation graph.</summary>
    public float Get(AnimationFloat parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetFloatByName(parameter.Name);
    }

    /// <summary>Read a bool parameter on the bound 2D animation graph.</summary>
    public bool Get(AnimationBool parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetBoolByName(parameter.Name);
    }

    /// <summary>Read an int parameter on the bound 2D animation graph.</summary>
    public int Get(AnimationInt parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetIntByName(parameter.Name);
    }

    internal void SetFloatByName(string name, float value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_float(Entity, (nint)ptr, bytes.Length, value),
                    "Animation2D float parameter write failed"
                );
            }
        }
    }

    internal void SetBoolByName(string name, bool value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_bool(
                        Entity,
                        (nint)ptr,
                        bytes.Length,
                        value ? (byte)1 : (byte)0
                    ),
                    "Animation2D bool parameter write failed"
                );
            }
        }
    }

    internal void SetIntByName(string name, int value)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_int(Entity, (nint)ptr, bytes.Length, value),
                    "Animation2D int parameter write failed"
                );
            }
        }
    }

    internal void SetTriggerByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_set_trigger(Entity, (nint)ptr, bytes.Length),
                    "Animation2D trigger parameter write failed"
                );
            }
        }
    }

    internal float GetFloatByName(string name)
    {
        var bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(name);
        unsafe
        {
            float result;
            fixed (byte* ptr = bytes)
            {
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_get_float(Entity, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation2D float parameter read failed"
                );
            }
            AnimationGuards.RequireFinite(result, nameof(GetFloatByName));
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
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_get_bool(Entity, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation2D bool parameter read failed"
                );
            }
            return Animation2DInterop.ReadBoolByte(result, nameof(Get));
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
                Animation2DInterop.ThrowIfFailed(
                    NativeMethods.acacia_animator2d_get_int(Entity, (nint)ptr, bytes.Length, (nint)(&result)),
                    "Animation2D int parameter read failed"
                );
            }
            return result;
        }
    }

    private static void RequireParameter(string? name, string argumentName)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Animation parameter is empty.", argumentName);
    }
}
