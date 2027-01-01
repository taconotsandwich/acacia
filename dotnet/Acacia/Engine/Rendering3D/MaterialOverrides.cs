using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The material property values one renderer draws in place of its material's own. Reach it through
/// the renderer: <see cref="MeshRenderer.MaterialOverrides"/>, <see cref="SkinnedMeshRenderer.MaterialOverrides"/>,
/// <see cref="BillboardRenderer.MaterialOverrides"/> or <see cref="Decal.MaterialOverrides"/>.
/// </summary>
/// <remarks>
/// A value is checked against the renderer's material by key and kind. A value set before the material has
/// loaded is held and checked when it loads; one the material does not take is dropped then. Changing the
/// renderer's material to one with another property layout clears the set. Every setter and
/// <see cref="Clear"/> throws a <see cref="MaterialOverrideException"/>, whose
/// <see cref="MaterialOverrideException.Error"/> says why, exactly when the engine refuses the call: the
/// node has no renderer or more than one, the material has no property with the key or not of this kind,
/// two property names share the key, a component is NaN or infinite, the texture is empty, or the set holds
/// the most entries it takes.
/// </remarks>
public sealed class MaterialOverrides
{
    internal MaterialOverrides(Entity entity)
    {
        Entity = entity;
    }

    /// <summary>The renderer's entity.</summary>
    internal Entity Entity { get; }

    /// <summary>Override a number, which reaches the shader as it is.</summary>
    public void SetFloat(MaterialPropertyKey key, float value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value) };
        SetUniform(key, PropertyKind.Float, words);
    }

    /// <summary>Override a vector, which reaches the shader as it is.</summary>
    public void SetVector2(MaterialPropertyKey key, Vector2 value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.X), Bits(value.Y) };
        SetUniform(key, PropertyKind.Vec2, words);
    }

    /// <summary>Override a vector, which reaches the shader as it is.</summary>
    public void SetVector3(MaterialPropertyKey key, Vector3 value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.X), Bits(value.Y), Bits(value.Z) };
        SetUniform(key, PropertyKind.Vec3, words);
    }

    /// <summary>Override a vector, which reaches the shader as it is.</summary>
    public void SetVector4(MaterialPropertyKey key, Vector4 value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.X), Bits(value.Y), Bits(value.Z), Bits(value.W) };
        SetUniform(key, PropertyKind.Vec4, words);
    }

    /// <summary>Override a color, in sRGB. The shader reads it as linear light.</summary>
    public void SetColor(MaterialPropertyKey key, Color value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.R), Bits(value.G), Bits(value.B), Bits(value.A) };
        SetUniform(key, PropertyKind.Color, words);
    }

    public void SetInt(MaterialPropertyKey key, int value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { unchecked((uint)value) };
        SetUniform(key, PropertyKind.Int, words);
    }

    public void SetUInt(MaterialPropertyKey key, uint value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { value };
        SetUniform(key, PropertyKind.UInt, words);
    }

    public void SetBool(MaterialPropertyKey key, bool value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { value ? 1u : 0u };
        SetUniform(key, PropertyKind.Bool, words);
    }

    /// <summary>Draw <paramref name="texture"/> for the texture property <paramref name="key"/>.</summary>
    /// <remarks>An empty reference throws; <see cref="Clear"/> restores the material's texture.</remarks>
    public unsafe void SetTexture(MaterialPropertyKey key, TextureRef texture)
    {
        FfiTextureRef ffi = texture.ToFfi();
        ThrowIfFailed(NativeMethods.acacia_material_overrides_set_texture(Entity, key.Bits, (nint)(&ffi)));
    }

    /// <summary>
    /// The override set for <paramref name="key"/>; <c>false</c> when the material's own value is drawn.
    /// Every <c>TryGet</c> reads the same way.
    /// </summary>
    public bool TryGetFloat(MaterialPropertyKey key, out float value)
    {
        Span<uint> words = stackalloc uint[1];
        bool present = TryGetUniform(key, PropertyKind.Float, words);
        value = present ? Float(words[0]) : default;
        return present;
    }

    public bool TryGetVector2(MaterialPropertyKey key, out Vector2 value)
    {
        Span<uint> words = stackalloc uint[2];
        bool present = TryGetUniform(key, PropertyKind.Vec2, words);
        value = present ? new Vector2(Float(words[0]), Float(words[1])) : default;
        return present;
    }

    public bool TryGetVector3(MaterialPropertyKey key, out Vector3 value)
    {
        Span<uint> words = stackalloc uint[3];
        bool present = TryGetUniform(key, PropertyKind.Vec3, words);
        value = present ? new Vector3(Float(words[0]), Float(words[1]), Float(words[2])) : default;
        return present;
    }

    public bool TryGetVector4(MaterialPropertyKey key, out Vector4 value)
    {
        Span<uint> words = stackalloc uint[4];
        bool present = TryGetUniform(key, PropertyKind.Vec4, words);
        value = present ? new Vector4(Float(words[0]), Float(words[1]), Float(words[2]), Float(words[3])) : default;
        return present;
    }

    /// <summary>The overriding color, in sRGB as it was set, if there is one.</summary>
    public bool TryGetColor(MaterialPropertyKey key, out Color value)
    {
        Span<uint> words = stackalloc uint[4];
        bool present = TryGetUniform(key, PropertyKind.Color, words);
        value = present ? new Color(Float(words[0]), Float(words[1]), Float(words[2]), Float(words[3])) : default;
        return present;
    }

    public bool TryGetInt(MaterialPropertyKey key, out int value)
    {
        Span<uint> words = stackalloc uint[1];
        bool present = TryGetUniform(key, PropertyKind.Int, words);
        value = present ? unchecked((int)words[0]) : default;
        return present;
    }

    public bool TryGetUInt(MaterialPropertyKey key, out uint value)
    {
        Span<uint> words = stackalloc uint[1];
        bool present = TryGetUniform(key, PropertyKind.UInt, words);
        value = present ? words[0] : default;
        return present;
    }

    public bool TryGetBool(MaterialPropertyKey key, out bool value)
    {
        Span<uint> words = stackalloc uint[1];
        bool present = TryGetUniform(key, PropertyKind.Bool, words);
        value = present && words[0] != 0;
        return present;
    }

    public unsafe bool TryGetTexture(MaterialPropertyKey key, out TextureRef texture)
    {
        FfiTextureRef ffi;
        byte present;
        ThrowIfFailed(
            NativeMethods.acacia_material_overrides_get_texture(Entity, key.Bits, (nint)(&ffi), (nint)(&present))
        );
        bool set = ReadPresent(present);
        texture = set ? TextureRef.FromFfi(ffi) : TextureRef.Empty;
        return set;
    }

    /// <summary>Draw the material's own value for <paramref name="key"/> again.</summary>
    public void Clear(MaterialPropertyKey key) =>
        ThrowIfFailed(NativeMethods.acacia_material_overrides_clear(Entity, key.Bits));

    /// <summary>Draw the material's own value for every property again.</summary>
    public void ClearAll() => ThrowIfFailed(NativeMethods.acacia_material_overrides_clear_all(Entity));

    private unsafe void SetUniform(MaterialPropertyKey key, PropertyKind kind, ReadOnlySpan<uint> words)
    {
        fixed (uint* wordsPtr = words)
        {
            ThrowIfFailed(
                NativeMethods.acacia_material_overrides_set_uniform(
                    Entity,
                    key.Bits,
                    (byte)kind,
                    (nint)wordsPtr,
                    (nuint)words.Length
                )
            );
        }
    }

    private unsafe bool TryGetUniform(MaterialPropertyKey key, PropertyKind kind, Span<uint> words)
    {
        byte present;
        fixed (uint* wordsPtr = words)
        {
            ThrowIfFailed(
                NativeMethods.acacia_material_overrides_get_uniform(
                    Entity,
                    key.Bits,
                    (byte)kind,
                    (nint)wordsPtr,
                    (nuint)words.Length,
                    (nint)(&present)
                )
            );
        }
        return ReadPresent(present);
    }

    private static bool ReadPresent(byte present) =>
        present switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    "Native material override read returned an invalid presence byte",
                    StatusCode.InternalError
                )
            ),
        };

    internal static void ThrowIfFailed(StatusCode status) =>
        MaterialOverrideException.ThrowIfFailed(status, "Native material override call failed");

    internal static uint Bits(float value) => unchecked((uint)BitConverter.SingleToInt32Bits(value));

    internal static float Float(uint value) => BitConverter.Int32BitsToSingle(unchecked((int)value));

    /// <summary>The engine's material property kind bytes, as the C ABI takes them.</summary>
    internal enum PropertyKind : byte
    {
        Float = 0,
        Vec2 = 1,
        Vec3 = 2,
        Vec4 = 3,
        Color = 4,
        Int = 5,
        UInt = 6,
        Bool = 7,
        Texture = 8,
    }
}
