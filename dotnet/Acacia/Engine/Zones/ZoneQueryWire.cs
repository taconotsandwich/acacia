#nullable enable

using System.Buffers;
using System.Buffers.Binary;
using System.Runtime.InteropServices;

namespace Acacia.Engine.Zones;

internal static unsafe class ZoneQueryWire
{
    internal delegate StatusCode ContributionsCall(
        ulong query,
        ulong binding,
        IntPtr eligibilityPtr,
        uint eligibilityLen,
        IntPtr outPtr,
        uint capacity,
        IntPtr required
    );

    internal delegate StatusCode ResolveCall(
        ulong query,
        ulong binding,
        IntPtr basePtr,
        uint baseLen,
        IntPtr eligibilityPtr,
        uint eligibilityLen,
        IntPtr outPtr,
        uint capacity,
        IntPtr required
    );

    internal delegate StatusCode HitsCall(ulong query, IntPtr outHits, uint capacity, IntPtr total);

    internal static int Hits(ulong queryHandle, Span<ZoneHit> destination, HitsCall call)
    {
        FfiZoneHit[] raw = ArrayPool<FfiZoneHit>.Shared.Rent(destination.Length);
        try
        {
            int total = ReadHits(queryHandle, raw.AsSpan(0, destination.Length), call);
            int copied = Math.Min(total, destination.Length);
            for (int i = 0; i < copied; i++)
                destination[i] = ZoneHit.FromFfi(in raw[i]);
            return total;
        }
        finally
        {
            ArrayPool<FfiZoneHit>.Shared.Return(raw);
        }
    }

    internal static int Hits(ulong queryHandle, List<ZoneHit> destination, HitsCall call)
    {
        ArgumentNullException.ThrowIfNull(destination);
        destination.Clear();
        FfiZoneHit[] raw = Array.Empty<FfiZoneHit>();
        int total = ReadHits(queryHandle, raw, call);
        while (total > raw.Length)
        {
            raw = new FfiZoneHit[total];
            total = ReadHits(queryHandle, raw, call);
        }
        destination.EnsureCapacity(total);
        for (int i = 0; i < total; i++)
            destination.Add(ZoneHit.FromFfi(in raw[i]));
        return total;
    }

    private static int ReadHits(ulong queryHandle, Span<FfiZoneHit> raw, HitsCall call)
    {
        uint total = 0;
        fixed (FfiZoneHit* hits = raw)
        {
            ZoneNative.Check(
                call(queryHandle, raw.IsEmpty ? IntPtr.Zero : (IntPtr)hits, checked((uint)raw.Length), (IntPtr)(&total))
            );
        }
        return checked((int)total);
    }

    internal static IReadOnlyList<ZoneContribution<T>> Contributions<T>(
        ulong queryHandle,
        ZoneType<T> type,
        Func<T, bool>? eligibility,
        ContributionsCall call
    )
    {
        ArgumentNullException.ThrowIfNull(type);
        SettingSchema schema = type.Schema;
        ZoneContribution<T>[] raw = ReadContributions(queryHandle, type, schema, null, call);
        if (eligibility is null || raw.Length == 0)
            return Array.AsReadOnly(raw);

        byte[] mask = BuildEligibilityMask(raw, eligibility);
        ZoneContribution<T>[] filtered = ReadContributions(queryHandle, type, schema, mask, call);
        return Array.AsReadOnly(filtered);
    }

    internal static T Resolve<T>(
        ulong queryHandle,
        ZoneType<T> type,
        T @base,
        Func<T, bool>? eligibility,
        ContributionsCall contributionsCall,
        ResolveCall resolveCall
    )
    {
        ArgumentNullException.ThrowIfNull(type);
        if (@base is null)
            throw new ArgumentNullException(nameof(@base));

        SettingSchema schema = type.Schema;
        byte[] baseBytes = ZoneException.Translate(() => type.Encode(@base).Encode());
        byte[]? mask = null;
        if (eligibility is not null)
        {
            ZoneContribution<T>[] raw = ReadContributions(queryHandle, type, schema, null, contributionsCall);
            if (raw.Length > 0)
                mask = BuildEligibilityMask(raw, eligibility);
        }

        byte[] resolvedBytes = ZoneNative.Read(
            (outPtr, cap, required) =>
            {
                fixed (byte* basePtr = baseBytes)
                fixed (byte* maskPtr = mask)
                {
                    return resolveCall(
                        queryHandle,
                        type.Handle,
                        (IntPtr)basePtr,
                        checked((uint)baseBytes.Length),
                        mask is null ? IntPtr.Zero : (IntPtr)maskPtr,
                        mask is null ? 0u : checked((uint)mask.Length),
                        outPtr,
                        cap,
                        required
                    );
                }
            }
        );
        SettingBlock block = ZoneException.Translate(() => SettingBlock.Decode(schema, resolvedBytes));
        return type.Decode(block);
    }

    private static ZoneContribution<T>[] ReadContributions<T>(
        ulong queryHandle,
        ZoneType<T> type,
        SettingSchema schema,
        byte[]? mask,
        ContributionsCall call
    )
    {
        byte[] packed = ZoneNative.Read(
            (outPtr, cap, required) =>
            {
                fixed (byte* maskPtr = mask)
                {
                    return call(
                        queryHandle,
                        type.Handle,
                        mask is null ? IntPtr.Zero : (IntPtr)maskPtr,
                        mask is null ? 0u : checked((uint)mask.Length),
                        outPtr,
                        cap,
                        required
                    );
                }
            }
        );
        return DecodeContributions(packed, type, schema);
    }

    private static byte[] BuildEligibilityMask<T>(ZoneContribution<T>[] raw, Func<T, bool> eligibility)
    {
        var mask = new byte[raw.Length];
        for (int i = 0; i < raw.Length; i++)
            mask[i] = eligibility(raw[i].Value) ? (byte)1 : (byte)0;
        return mask;
    }

    private static ZoneContribution<T>[] DecodeContributions<T>(byte[] packed, ZoneType<T> type, SettingSchema schema)
    {
        if (packed.Length == 0)
            return Array.Empty<ZoneContribution<T>>();
        if (packed.Length < 8)
            throw new ZoneException(ZoneErrorCode.InvalidValue, "Packed zone contributions header is truncated.");

        int headerSize = Marshal.SizeOf<FfiZoneContributionHeader>();
        int count = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(0, 4)));
        int payloadStart = checked(8 + count * headerSize);
        if (packed.Length < payloadStart)
            throw new ZoneException(ZoneErrorCode.InvalidValue, "Packed zone contribution table is truncated.");

        var result = new ZoneContribution<T>[count];
        for (int i = 0; i < count; i++)
        {
            int headerOffset = 8 + i * headerSize;
            var header = MemoryMarshal.Read<FfiZoneContributionHeader>(packed.AsSpan(headerOffset, headerSize));
            int blockStart = checked(payloadStart + (int)header.BlockOffset);
            int blockLen = checked((int)header.BlockLen);
            if (blockStart + blockLen > packed.Length)
                throw new ZoneException(ZoneErrorCode.InvalidValue, "Packed zone contribution block is out of bounds.");

            byte[] blockBytes = packed.AsSpan(blockStart, blockLen).ToArray();
            SettingBlock block = ZoneException.Translate(() => SettingBlock.Decode(schema, blockBytes));
            T value = type.Decode(block);
            Guid profileGuid = header.ProfileId.ToGuid();
            AssetRef<ZoneProfileAsset> profile =
                profileGuid == Guid.Empty
                    ? AssetRef<ZoneProfileAsset>.Empty
                    : AssetRef<ZoneProfileAsset>.From(profileGuid);

            result[i] = new ZoneContribution<T>(
                header.Entity,
                profile,
                header.Priority,
                header.IsGlobal != 0,
                header.Factor,
                header.ResolvedWeight,
                value
            );
        }
        return result;
    }
}
