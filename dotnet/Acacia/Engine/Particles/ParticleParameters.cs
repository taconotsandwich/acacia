using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Particles;

/// <summary>
/// The named parameters of one particle system: the values its
/// <see cref="ParticleEffectAsset"/> declares, overridden per instance.
/// </summary>
/// <remarks>
/// <para>
/// A setter stores an override on this system only; other systems playing the
/// same effect keep the effect's defaults. An override whose type differs from
/// the declared one is ignored at runtime with a warning, and an override of a
/// name the effect does not declare waits until an effect that declares it
/// loads.
/// </para>
/// <para>
/// A getter reads the value the system runs with: its override when one
/// applies, otherwise the effect's default. Nothing is declared until the
/// effect has loaded, so reads before then find no parameter.
/// </para>
/// </remarks>
public readonly struct ParticleParameters
{
    private const byte KindFloat = 0;
    private const byte KindInt = 1;
    private const byte KindBool = 2;
    private const byte KindVector2 = 3;
    private const byte KindVector3 = 4;
    private const byte KindColor = 5;

    private readonly ParticleSystemNative? _native;

    internal ParticleParameters(ParticleSystemNative native) => _native = native;

    private ParticleSystemNative Native =>
        _native ?? throw new InvalidOperationException("A default ParticleParameters belongs to no particle system.");

    /// <summary>Whether the effect declares <paramref name="parameter"/>.</summary>
    public unsafe bool Has(ParticleParameter parameter)
    {
        ParticleSystemNative native = Native;
        byte has;
        fixed (byte* name = parameter.Utf8)
        {
            native.Check(native.NativeHasParameter((nint)name, parameter.Utf8.Length, (nint)(&has)));
        }
        return RuntimeReferenceGuards.ReadBoolByte(has, $"{native.TypeName}.Parameters.Has");
    }

    /// <summary>
    /// Drop this system's override of <paramref name="parameter"/>, so the
    /// effect's default applies again.
    /// </summary>
    /// <returns>Whether there was an override.</returns>
    public unsafe bool Reset(ParticleParameter parameter)
    {
        ParticleSystemNative native = Native;
        byte removed;
        fixed (byte* name = parameter.Utf8)
        {
            native.Check(native.NativeResetParameter((nint)name, parameter.Utf8.Length, (nint)(&removed)));
        }
        return RuntimeReferenceGuards.ReadBoolByte(removed, $"{native.TypeName}.Parameters.Reset");
    }

    /// <summary>
    /// Drop every override on this system, so every parameter reads its
    /// effect's default again.
    /// </summary>
    public void Clear()
    {
        ParticleSystemNative native = Native;
        native.Check(native.NativeClearParameters());
    }

    /// <summary>Override a <c>Float</c> parameter.</summary>
    public void SetFloat(ParticleParameter parameter, float value)
    {
        RequireFinite([value]);
        Set(parameter, new FfiParticleParameterValue { X = value, Kind = KindFloat });
    }

    /// <summary>Override an <c>Int</c> parameter.</summary>
    public void SetInt(ParticleParameter parameter, int value) =>
        Set(
            parameter,
            new FfiParticleParameterValue
            {
                X = value,
                IntValue = value,
                Kind = KindInt,
            }
        );

    /// <summary>Override a <c>Bool</c> parameter.</summary>
    public void SetBool(ParticleParameter parameter, bool value) =>
        Set(parameter, new FfiParticleParameterValue { X = value ? 1f : 0f, Kind = KindBool });

    /// <summary>Override a <c>Vec2</c> parameter.</summary>
    public void SetVector2(ParticleParameter parameter, Vector2 value)
    {
        RequireFinite([value.X, value.Y]);
        Set(
            parameter,
            new FfiParticleParameterValue
            {
                X = value.X,
                Y = value.Y,
                Kind = KindVector2,
            }
        );
    }

    /// <summary>Override a <c>Vec3</c> parameter.</summary>
    public void SetVector3(ParticleParameter parameter, Vector3 value)
    {
        RequireFinite([value.X, value.Y, value.Z]);
        Set(
            parameter,
            new FfiParticleParameterValue
            {
                X = value.X,
                Y = value.Y,
                Z = value.Z,
                Kind = KindVector3,
            }
        );
    }

    /// <summary>
    /// Override a <c>Color</c> parameter with a linear RGBA value; components
    /// may exceed 1 for HDR colors.
    /// </summary>
    public void SetColor(ParticleParameter parameter, Vector4 value)
    {
        RequireFinite([value.X, value.Y, value.Z, value.W]);
        Set(
            parameter,
            new FfiParticleParameterValue
            {
                X = value.X,
                Y = value.Y,
                Z = value.Z,
                W = value.W,
                Kind = KindColor,
            }
        );
    }

    /// <summary>
    /// Override a <c>Color</c> parameter with an sRGB color, which is converted
    /// to the linear value the effect reads.
    /// </summary>
    public void SetColor(ParticleParameter parameter, Color value) => SetColor(parameter, value.ToLinear());

    /// <summary>Read a <c>Float</c> parameter.</summary>
    /// <exception cref="InvalidOperationException">The effect declares no such <c>Float</c> parameter.</exception>
    public float GetFloat(ParticleParameter parameter) => Get(parameter, KindFloat, "Float").X;

    /// <summary>Read an <c>Int</c> parameter.</summary>
    /// <exception cref="InvalidOperationException">The effect declares no such <c>Int</c> parameter.</exception>
    public int GetInt(ParticleParameter parameter) => Get(parameter, KindInt, "Int").IntValue;

    /// <summary>Read a <c>Bool</c> parameter.</summary>
    /// <exception cref="InvalidOperationException">The effect declares no such <c>Bool</c> parameter.</exception>
    public bool GetBool(ParticleParameter parameter) => Get(parameter, KindBool, "Bool").X != 0f;

    /// <summary>Read a <c>Vec2</c> parameter.</summary>
    /// <exception cref="InvalidOperationException">The effect declares no such <c>Vec2</c> parameter.</exception>
    public Vector2 GetVector2(ParticleParameter parameter)
    {
        FfiParticleParameterValue value = Get(parameter, KindVector2, "Vec2");
        return new Vector2(value.X, value.Y);
    }

    /// <summary>Read a <c>Vec3</c> parameter.</summary>
    /// <exception cref="InvalidOperationException">The effect declares no such <c>Vec3</c> parameter.</exception>
    public Vector3 GetVector3(ParticleParameter parameter)
    {
        FfiParticleParameterValue value = Get(parameter, KindVector3, "Vec3");
        return new Vector3(value.X, value.Y, value.Z);
    }

    /// <summary>Read a <c>Color</c> parameter as linear RGBA.</summary>
    /// <exception cref="InvalidOperationException">The effect declares no such <c>Color</c> parameter.</exception>
    public Vector4 GetColor(ParticleParameter parameter)
    {
        FfiParticleParameterValue value = Get(parameter, KindColor, "Color");
        return new Vector4(value.X, value.Y, value.Z, value.W);
    }

    /// <summary>Read a <c>Float</c> parameter, if the effect declares one by that name.</summary>
    public bool TryGetFloat(ParticleParameter parameter, out float value)
    {
        bool found = TryGet(parameter, KindFloat, out FfiParticleParameterValue raw);
        value = found ? raw.X : default;
        return found;
    }

    /// <summary>Read an <c>Int</c> parameter, if the effect declares one by that name.</summary>
    public bool TryGetInt(ParticleParameter parameter, out int value)
    {
        bool found = TryGet(parameter, KindInt, out FfiParticleParameterValue raw);
        value = found ? raw.IntValue : default;
        return found;
    }

    /// <summary>Read a <c>Bool</c> parameter, if the effect declares one by that name.</summary>
    public bool TryGetBool(ParticleParameter parameter, out bool value)
    {
        bool found = TryGet(parameter, KindBool, out FfiParticleParameterValue raw);
        value = found && raw.X != 0f;
        return found;
    }

    /// <summary>Read a <c>Vec2</c> parameter, if the effect declares one by that name.</summary>
    public bool TryGetVector2(ParticleParameter parameter, out Vector2 value)
    {
        bool found = TryGet(parameter, KindVector2, out FfiParticleParameterValue raw);
        value = found ? new Vector2(raw.X, raw.Y) : default;
        return found;
    }

    /// <summary>Read a <c>Vec3</c> parameter, if the effect declares one by that name.</summary>
    public bool TryGetVector3(ParticleParameter parameter, out Vector3 value)
    {
        bool found = TryGet(parameter, KindVector3, out FfiParticleParameterValue raw);
        value = found ? new Vector3(raw.X, raw.Y, raw.Z) : default;
        return found;
    }

    /// <summary>Read a <c>Color</c> parameter as linear RGBA, if the effect declares one by that name.</summary>
    public bool TryGetColor(ParticleParameter parameter, out Vector4 value)
    {
        bool found = TryGet(parameter, KindColor, out FfiParticleParameterValue raw);
        value = found ? new Vector4(raw.X, raw.Y, raw.Z, raw.W) : default;
        return found;
    }

    private static void RequireFinite(ReadOnlySpan<float> lanes) =>
        ParticleSystemException.RequireFinite(lanes, ParticleSystemError.ParameterNotFinite, "A parameter value");

    private unsafe void Set(ParticleParameter parameter, FfiParticleParameterValue value)
    {
        ParticleSystemNative native = Native;
        fixed (byte* name = parameter.Utf8)
        {
            native.Check(native.NativeSetParameter((nint)name, parameter.Utf8.Length, (nint)(&value)));
        }
    }

    private FfiParticleParameterValue Get(ParticleParameter parameter, byte kind, string kindName)
    {
        if (!TryGet(parameter, kind, out FfiParticleParameterValue value))
        {
            throw new InvalidOperationException(
                $"The effect of this {Native.TypeName} declares no {kindName} parameter '{parameter.Name}'."
            );
        }
        return value;
    }

    private unsafe bool TryGet(ParticleParameter parameter, byte kind, out FfiParticleParameterValue value)
    {
        ParticleSystemNative native = Native;
        FfiParticleParameterValue raw;
        StatusCode status;
        fixed (byte* name = parameter.Utf8)
        {
            status = native.NativeGetParameter((nint)name, parameter.Utf8.Length, (nint)(&raw));
        }
        if (status == StatusCode.InvalidArgument)
        {
            // The effect declares no such parameter (the name itself was
            // validated when it was encoded).
            NativeErrors.TakeLastError();
            value = default;
            return false;
        }
        native.Check(status);
        value = raw;
        return raw.Kind == kind;
    }
}
