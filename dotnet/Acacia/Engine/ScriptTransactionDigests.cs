using System.Buffers.Binary;
using System.IO.Hashing;
using System.Numerics;

namespace Acacia.Engine;

internal static class ScriptTransactionDigests
{
    private const ulong NonzeroFallback = 0xa5a55a5ad3c4b2e1;
    private static ReadOnlySpan<byte> PlanDomain => "acacia-script-plan\0"u8;
    private static ReadOnlySpan<byte> RetirementDomain => "acacia-script-retirement-ack\0"u8;
    private static ReadOnlySpan<byte> TerminalDomain => "acacia-script-terminal\0"u8;

    internal static ScriptDigest128 Plan(
        ulong tableOwnerId,
        ReadOnlySpan<byte> fixedBytes,
        IReadOnlyList<KeyValuePair<string, ReadOnlyMemory<byte>>> dynamicFields,
        IReadOnlyList<ScriptAdoptionIdentityRecord> adoptions,
        IReadOnlyList<ScriptRetirementIdentityRecord> retirements
    )
    {
        ArgumentNullException.ThrowIfNull(dynamicFields);
        ArgumentNullException.ThrowIfNull(adoptions);
        ArgumentNullException.ThrowIfNull(retirements);
        using var stream = new MemoryStream();
        stream.Write(PlanDomain);
        WriteU64(stream, tableOwnerId);
        WriteBytes(stream, fixedBytes);
        KeyValuePair<byte[], ReadOnlyMemory<byte>>[] ordered = dynamicFields
            .Select(field => new KeyValuePair<byte[], ReadOnlyMemory<byte>>(
                RuntimeReferenceGuards.StrictUtf8.GetBytes(field.Key),
                field.Value
            ))
            .OrderBy(static field => field.Key, ByteArrayComparer.Instance)
            .ToArray();
        WriteU32(stream, checked((uint)ordered.Length));
        foreach (KeyValuePair<byte[], ReadOnlyMemory<byte>> field in ordered)
        {
            WriteBytes(stream, field.Key);
            WriteBytes(stream, field.Value.Span);
        }
        WriteU32(stream, checked((uint)adoptions.Count));
        foreach (ScriptAdoptionIdentityRecord adoption in adoptions)
            WriteAdoption(stream, adoption);
        WriteU32(stream, checked((uint)retirements.Count));
        foreach (ScriptRetirementIdentityRecord retirement in retirements)
            WriteRetirement(stream, retirement);
        return Hash(stream);
    }

    internal static ScriptDigest128 RetirementAcknowledgement(
        ScriptDigest128 plan,
        IReadOnlyList<ScriptRetirementIdentityRecord> retirements
    )
    {
        ArgumentNullException.ThrowIfNull(retirements);
        using var stream = new MemoryStream();
        stream.Write(RetirementDomain);
        WriteU64(stream, plan.Low);
        WriteU64(stream, plan.High);
        WriteU32(stream, checked((uint)retirements.Count));
        foreach (ScriptRetirementIdentityRecord retirement in retirements)
            WriteRetirement(stream, retirement);
        return Hash(stream);
    }

    internal static ulong Terminal(
        ScriptDigest128 plan,
        ulong ownerRevision,
        ulong fixedRevision,
        ulong graphRevision,
        ulong tableOwnerId,
        uint adoptedCount,
        uint retiredCount
    )
    {
        using var stream = new MemoryStream();
        stream.Write(TerminalDomain);
        WriteU64(stream, plan.Low);
        WriteU64(stream, plan.High);
        WriteU64(stream, ownerRevision);
        WriteU64(stream, fixedRevision);
        WriteU64(stream, graphRevision);
        WriteU64(stream, tableOwnerId);
        WriteU32(stream, adoptedCount);
        WriteU32(stream, retiredCount);
        ScriptDigest128 digest = Hash(stream);
        ulong folded = digest.Low ^ BitOperations.RotateLeft(digest.High, 1);
        return folded == 0 ? NonzeroFallback : folded;
    }

    private static void WriteAdoption(Stream stream, ScriptAdoptionIdentityRecord adoption)
    {
        WriteU32(stream, adoption.LocalId);
        WriteU64(stream, adoption.TableOwnerId);
        WriteU64(stream, adoption.ReferenceId);
        WriteU64(stream, adoption.TypeId);
        WriteU64(stream, adoption.LayoutId);
    }

    private static void WriteRetirement(Stream stream, ScriptRetirementIdentityRecord retirement)
    {
        WriteU64(stream, retirement.TableOwnerId);
        WriteU64(stream, retirement.ReferenceId);
        WriteU64(stream, retirement.TypeId);
        WriteU64(stream, retirement.LayoutId);
        WriteU64(stream, retirement.GcHandle);
        WriteU32(stream, (uint)retirement.Reason);
    }

    private static void WriteBytes(Stream stream, ReadOnlySpan<byte> bytes)
    {
        WriteU32(stream, checked((uint)bytes.Length));
        stream.Write(bytes);
    }

    private static void WriteU32(Stream stream, uint value)
    {
        Span<byte> bytes = stackalloc byte[sizeof(uint)];
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);
        stream.Write(bytes);
    }

    private static void WriteU64(Stream stream, ulong value)
    {
        Span<byte> bytes = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, value);
        stream.Write(bytes);
    }

    private static ScriptDigest128 Hash(MemoryStream stream)
    {
        UInt128 hash = XxHash128.HashToUInt128(stream.GetBuffer().AsSpan(0, checked((int)stream.Length)));
        return new ScriptDigest128((ulong)hash, (ulong)(hash >> 64));
    }

    private sealed class ByteArrayComparer : IComparer<byte[]>
    {
        internal static ByteArrayComparer Instance { get; } = new();

        public int Compare(byte[]? left, byte[]? right)
        {
            if (ReferenceEquals(left, right))
                return 0;
            if (left is null)
                return -1;
            if (right is null)
                return 1;
            return left.AsSpan().SequenceCompareTo(right);
        }
    }
}
