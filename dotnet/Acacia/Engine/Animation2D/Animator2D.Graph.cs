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
                Animator2DException.ThrowIfFailed(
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
                GraphInstanceException.ThrowIfFailed(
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
        SetFloat(parameter.Interned!, value);
    }

    /// <summary>Set a bool parameter on the bound 2D animation graph.</summary>
    public void Set(AnimationBool parameter, bool value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetBool(parameter.Interned!, value);
    }

    /// <summary>Set an int parameter on the bound 2D animation graph.</summary>
    public void Set(AnimationInt parameter, int value)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetInt(parameter.Interned!, value);
    }

    /// <summary>Fire a trigger parameter on the bound 2D animation graph.</summary>
    public void Trigger(AnimationTrigger parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        SetTrigger(parameter.Interned!);
    }

    /// <summary>Read a float parameter on the bound 2D animation graph.</summary>
    public float Get(AnimationFloat parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetFloat(parameter.Interned!);
    }

    /// <summary>Read a bool parameter on the bound 2D animation graph.</summary>
    public bool Get(AnimationBool parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetBool(parameter.Interned!);
    }

    /// <summary>Read an int parameter on the bound 2D animation graph.</summary>
    public int Get(AnimationInt parameter)
    {
        RequireParameter(parameter.Name, nameof(parameter));
        return GetInt(parameter.Interned!);
    }

    /// <summary>
    /// Set a float parameter by name, for the timeline override binder, which has only the parameter
    /// names of the authored asset.
    /// </summary>
    internal void SetFloatByName(string name, float value) => SetFloat(AnimationParameterName.Of(name), value);

    /// <summary>Read a float parameter by name, for the timeline override binder's snapshot and restore.</summary>
    internal float GetFloatByName(string name) => GetFloat(AnimationParameterName.Of(name));

    private void SetFloat(AnimationParameterName parameter, float value) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_float(Entity, parameter.Raw(), value),
            "Animation2D float parameter write failed"
        );

    private void SetBool(AnimationParameterName parameter, bool value) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_bool(Entity, parameter.Raw(), value ? (byte)1 : (byte)0),
            "Animation2D bool parameter write failed"
        );

    private void SetInt(AnimationParameterName parameter, int value) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_int(Entity, parameter.Raw(), value),
            "Animation2D int parameter write failed"
        );

    private void SetTrigger(AnimationParameterName parameter) =>
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_set_trigger(Entity, parameter.Raw()),
            "Animation2D trigger parameter write failed"
        );

    private unsafe float GetFloat(AnimationParameterName parameter)
    {
        float result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_float(Entity, parameter.Raw(), (nint)(&result)),
            "Animation2D float parameter read failed"
        );
        AnimationGuards.RequireFinite(result, nameof(Get));
        return result;
    }

    private unsafe bool GetBool(AnimationParameterName parameter)
    {
        byte result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_bool(Entity, parameter.Raw(), (nint)(&result)),
            "Animation2D bool parameter read failed"
        );
        return Animation2DInterop.ReadBoolByte(result, nameof(Get));
    }

    private unsafe int GetInt(AnimationParameterName parameter)
    {
        int result;
        Animator2DException.ThrowIfFailed(
            NativeMethods.acacia_animator2d_get_int(Entity, parameter.Raw(), (nint)(&result)),
            "Animation2D int parameter read failed"
        );
        return result;
    }

    private static void RequireParameter(string? name, string argumentName)
    {
        if (string.IsNullOrWhiteSpace(name))
            throw new ArgumentException("Animation parameter is empty.", argumentName);
    }
}
