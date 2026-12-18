using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

public abstract class ProjectMaterial
{
    private readonly ulong _idLo;
    private readonly ulong _idHi;
    private readonly ulong _bindingSignature;

    protected ProjectMaterial(AssetRef<MaterialAsset> asset, ulong bindingSignature)
    {
        if (asset.IsEmpty)
            throw new ArgumentException("Project material asset must not be empty.", nameof(asset));

        Asset = asset;
        (_idLo, _idHi) = Material.GuidToLoHi(asset.Id.Value);
        _bindingSignature = bindingSignature;
    }

    public AssetRef<MaterialAsset> Asset { get; }

    public void ClearOverrides() =>
        Material.ThrowIfFailed(NativeMethods.acacia_project_material_clear_overrides(_idLo, _idHi, _bindingSignature));

    protected float GetFloat(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[1];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Float, words);
        return BitConverter.Int32BitsToSingle(unchecked((int)words[0]));
    }

    protected void SetFloat(ulong propertyKey, float value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { unchecked((uint)BitConverter.SingleToInt32Bits(value)) };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Float, words);
    }

    protected Vector2 GetVector2(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[2];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Vec2, words);
        return new Vector2(Float(words[0]), Float(words[1]));
    }

    protected void SetVector2(ulong propertyKey, Vector2 value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.X), Bits(value.Y) };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Vec2, words);
    }

    protected Vector3 GetVector3(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[3];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Vec3, words);
        return new Vector3(Float(words[0]), Float(words[1]), Float(words[2]));
    }

    protected void SetVector3(ulong propertyKey, Vector3 value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.X), Bits(value.Y), Bits(value.Z) };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Vec3, words);
    }

    protected Vector4 GetVector4(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[4];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Vec4, words);
        return new Vector4(Float(words[0]), Float(words[1]), Float(words[2]), Float(words[3]));
    }

    protected void SetVector4(ulong propertyKey, Vector4 value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.X), Bits(value.Y), Bits(value.Z), Bits(value.W) };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Vec4, words);
    }

    protected Color GetColor(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[4];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Color, words);
        return new Color(Float(words[0]), Float(words[1]), Float(words[2]), Float(words[3]));
    }

    protected void SetColor(ulong propertyKey, Color value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { Bits(value.R), Bits(value.G), Bits(value.B), Bits(value.A) };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Color, words);
    }

    protected int GetInt(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[1];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Int, words);
        return unchecked((int)words[0]);
    }

    protected void SetInt(ulong propertyKey, int value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { unchecked((uint)value) };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Int, words);
    }

    protected uint GetUInt(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[1];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.UInt, words);
        return words[0];
    }

    protected void SetUInt(ulong propertyKey, uint value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { value };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.UInt, words);
    }

    protected bool GetBool(ulong propertyKey)
    {
        Span<uint> words = stackalloc uint[1];
        GetUniform(propertyKey, ProjectMaterialPropertyKind.Bool, words);
        return words[0] != 0;
    }

    protected void SetBool(ulong propertyKey, bool value)
    {
        ReadOnlySpan<uint> words = stackalloc uint[] { value ? 1u : 0u };
        SetUniform(propertyKey, ProjectMaterialPropertyKind.Bool, words);
    }

    protected unsafe AssetRef<TextureAsset> GetTexture(ulong propertyKey)
    {
        byte* assetId = stackalloc byte[16];
        Material.ThrowIfFailed(
            NativeMethods.acacia_project_material_get_texture(
                _idLo,
                _idHi,
                _bindingSignature,
                propertyKey,
                (nint)assetId
            )
        );
        Guid id = UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(assetId, 16));
        return id == Guid.Empty ? AssetRef<TextureAsset>.Empty : AssetRef<TextureAsset>.From(id);
    }

    protected unsafe void SetTexture(ulong propertyKey, AssetRef<TextureAsset> value)
    {
        byte* assetId = stackalloc byte[16];
        UuidConvert.ToBigEndian(value.Id.Value, new Span<byte>(assetId, 16));
        Material.ThrowIfFailed(
            NativeMethods.acacia_project_material_set_texture(
                _idLo,
                _idHi,
                _bindingSignature,
                propertyKey,
                (nint)assetId
            )
        );
    }

    private unsafe void GetUniform(ulong propertyKey, ProjectMaterialPropertyKind kind, Span<uint> words)
    {
        fixed (uint* wordsPtr = words)
        {
            Material.ThrowIfFailed(
                NativeMethods.acacia_project_material_get_uniform(
                    _idLo,
                    _idHi,
                    _bindingSignature,
                    propertyKey,
                    (byte)kind,
                    (nint)wordsPtr,
                    (nuint)words.Length
                )
            );
        }
    }

    private unsafe void SetUniform(ulong propertyKey, ProjectMaterialPropertyKind kind, ReadOnlySpan<uint> words)
    {
        fixed (uint* wordsPtr = words)
        {
            Material.ThrowIfFailed(
                NativeMethods.acacia_project_material_set_uniform(
                    _idLo,
                    _idHi,
                    _bindingSignature,
                    propertyKey,
                    (byte)kind,
                    (nint)wordsPtr,
                    (nuint)words.Length
                )
            );
        }
    }

    private static uint Bits(float value) => unchecked((uint)BitConverter.SingleToInt32Bits(value));

    private static float Float(uint value) => BitConverter.Int32BitsToSingle(unchecked((int)value));

    private enum ProjectMaterialPropertyKind : byte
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
