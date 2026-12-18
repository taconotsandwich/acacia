using System.Buffers.Binary;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Physically based material using a metallic-roughness workflow.
/// </summary>
public sealed partial class PbrMaterial : Material
{
    /// <summary>Wrap an existing PBR material by its lo/hi UUID halves.</summary>
    internal PbrMaterial(ulong idLo, ulong idHi)
        : base(idLo, idHi) { }

    /// <summary>Create a new PBR material with default white color, metallic 0, and roughness 0.5.</summary>
    public PbrMaterial()
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(NativeMethods.acacia_material_create_pbr(IdLo, IdHi, 1f, 1f, 1f, 1f, 0f, 0.5f));
    }

    /// <summary>Create a new PBR material with the given base color and PBR parameters.</summary>
    public PbrMaterial(Color baseColor, float metallic = 0f, float roughness = 0.5f)
        : this(GuidToLoHi(Guid.NewGuid()))
    {
        ThrowIfFailed(
            NativeMethods.acacia_material_create_pbr(
                IdLo,
                IdHi,
                baseColor.R,
                baseColor.G,
                baseColor.B,
                baseColor.A,
                metallic,
                roughness
            )
        );
    }

    private PbrMaterial((ulong lo, ulong hi) id)
        : base(id.lo, id.hi) { }

    private unsafe uint[] ReadWords(byte slot, int count)
    {
        uint[] words = new uint[count];
        fixed (uint* pointer = words)
            ThrowIfFailed(NativeMethods.acacia_material_get_pbr_slot(IdLo, IdHi, slot, (nint)pointer, (nuint)count));
        return words;
    }

    private unsafe void WriteWords(byte slot, uint[] words)
    {
        fixed (uint* pointer = words)
            ThrowIfFailed(
                NativeMethods.acacia_material_set_pbr_slot(IdLo, IdHi, slot, (nint)pointer, (nuint)words.Length)
            );
    }

    private static float ReadFloat(uint[] words, int offset) => BitConverter.UInt32BitsToSingle(words[offset]);

    private static void WriteFloat(uint[] words, int offset, float value) =>
        words[offset] = BitConverter.SingleToUInt32Bits(value);

    private static Vector3 ReadColor(uint[] words, int offset) =>
        new(ReadFloat(words, offset), ReadFloat(words, offset + 1), ReadFloat(words, offset + 2));

    private static void WriteColor(uint[] words, int offset, Vector3 value)
    {
        WriteFloat(words, offset, value.X);
        WriteFloat(words, offset + 1, value.Y);
        WriteFloat(words, offset + 2, value.Z);
    }

    private static AssetRef<T> ReadAsset<T>(uint[] words, int offset)
        where T : Asset
    {
        Span<byte> bytes = stackalloc byte[16];
        for (int index = 0; index < 4; index++)
            BinaryPrimitives.WriteUInt32BigEndian(bytes.Slice(index * 4, 4), words[offset + index]);
        return AssetRef<T>.From(AssetId.FromUuid(UuidConvert.FromBigEndian(bytes)));
    }

    private static void WriteAsset<T>(uint[] words, int offset, AssetRef<T> texture)
        where T : Asset
    {
        Span<byte> bytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(texture.Id.Value, bytes);
        for (int index = 0; index < 4; index++)
            words[offset + index] = BinaryPrimitives.ReadUInt32BigEndian(bytes.Slice(index * 4, 4));
    }

    private static TextureSampler[] ReadSamplers(uint[] words)
    {
        TextureSampler[] samplers = new TextureSampler[10];
        for (int index = 0; index < samplers.Length; index++)
        {
            int offset = index * 5;
            samplers[index] = new TextureSampler
            {
                WrapU = (TextureWrapMode)words[offset],
                WrapV = (TextureWrapMode)words[offset + 1],
                Mag = (FilterMode)words[offset + 2],
                Min = (FilterMode)words[offset + 3],
                Mip = (FilterMode)words[offset + 4],
            };
        }
        return samplers;
    }

    private static void WriteSamplers(uint[] words, TextureSampler[] samplers)
    {
        ArgumentNullException.ThrowIfNull(samplers);
        if (samplers.Length != 10)
            throw new ArgumentException("PBR materials require ten sampler settings.", nameof(samplers));
        for (int index = 0; index < samplers.Length; index++)
        {
            int offset = index * 5;
            words[offset] = (uint)samplers[index].WrapU;
            words[offset + 1] = (uint)samplers[index].WrapV;
            words[offset + 2] = (uint)samplers[index].Mag;
            words[offset + 3] = (uint)samplers[index].Min;
            words[offset + 4] = (uint)samplers[index].Mip;
        }
    }
}
