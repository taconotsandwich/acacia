using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The typed view of one renderer's project material that the source generator emits for a material
/// shader with a <c>managed_type</c>. Its setters write the renderer's <see cref="Overrides"/>; its
/// getters return the drawn value: the override when one is set, else the material's own value.
/// </summary>
[NoRustTwin("generated per project shader; Rust uses MaterialOverrides with MaterialPropertyKey")]
public abstract class ProjectMaterial
{
    protected ProjectMaterial(MaterialOverrides overrides)
    {
        ArgumentNullException.ThrowIfNull(overrides);
        Overrides = overrides;
    }

    /// <summary>The renderer's override set this view writes.</summary>
    public MaterialOverrides Overrides { get; }

    /// <summary>Draw the material's own value for every property again.</summary>
    public void ClearOverrides() => Overrides.ClearAll();

    protected float GetFloat(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[1];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Float, words);
        return MaterialOverrides.Float(words[0]);
    }

    protected void SetFloat(MaterialPropertyKey key, float value) => Overrides.SetFloat(key, value);

    protected Vector2 GetVector2(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[2];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Vec2, words);
        return new Vector2(MaterialOverrides.Float(words[0]), MaterialOverrides.Float(words[1]));
    }

    protected void SetVector2(MaterialPropertyKey key, Vector2 value) => Overrides.SetVector2(key, value);

    protected Vector3 GetVector3(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[3];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Vec3, words);
        return new Vector3(
            MaterialOverrides.Float(words[0]),
            MaterialOverrides.Float(words[1]),
            MaterialOverrides.Float(words[2])
        );
    }

    protected void SetVector3(MaterialPropertyKey key, Vector3 value) => Overrides.SetVector3(key, value);

    protected Vector4 GetVector4(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[4];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Vec4, words);
        return new Vector4(
            MaterialOverrides.Float(words[0]),
            MaterialOverrides.Float(words[1]),
            MaterialOverrides.Float(words[2]),
            MaterialOverrides.Float(words[3])
        );
    }

    protected void SetVector4(MaterialPropertyKey key, Vector4 value) => Overrides.SetVector4(key, value);

    protected Color GetColor(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[4];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Color, words);
        return new Color(
            MaterialOverrides.Float(words[0]),
            MaterialOverrides.Float(words[1]),
            MaterialOverrides.Float(words[2]),
            MaterialOverrides.Float(words[3])
        );
    }

    protected void SetColor(MaterialPropertyKey key, Color value) => Overrides.SetColor(key, value);

    protected int GetInt(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[1];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Int, words);
        return unchecked((int)words[0]);
    }

    protected void SetInt(MaterialPropertyKey key, int value) => Overrides.SetInt(key, value);

    protected uint GetUInt(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[1];
        ReadDrawn(key, MaterialOverrides.PropertyKind.UInt, words);
        return words[0];
    }

    protected void SetUInt(MaterialPropertyKey key, uint value) => Overrides.SetUInt(key, value);

    protected bool GetBool(MaterialPropertyKey key)
    {
        Span<uint> words = stackalloc uint[1];
        ReadDrawn(key, MaterialOverrides.PropertyKind.Bool, words);
        return words[0] != 0;
    }

    protected void SetBool(MaterialPropertyKey key, bool value) => Overrides.SetBool(key, value);

    protected unsafe TextureRef GetTexture(MaterialPropertyKey key)
    {
        FfiTextureRef texture;
        MaterialOverrides.ThrowIfFailed(
            NativeMethods.acacia_project_material_get_texture(Overrides.Entity, key.Bits, (nint)(&texture))
        );
        return TextureRef.FromFfi(texture);
    }

    protected void SetTexture(MaterialPropertyKey key, TextureRef value) => Overrides.SetTexture(key, value);

    private unsafe void ReadDrawn(MaterialPropertyKey key, MaterialOverrides.PropertyKind kind, Span<uint> words)
    {
        fixed (uint* wordsPtr = words)
        {
            MaterialOverrides.ThrowIfFailed(
                NativeMethods.acacia_project_material_get_uniform(
                    Overrides.Entity,
                    key.Bits,
                    (byte)kind,
                    (nint)wordsPtr,
                    (nuint)words.Length
                )
            );
        }
    }
}
