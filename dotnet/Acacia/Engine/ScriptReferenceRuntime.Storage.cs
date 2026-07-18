using System.ComponentModel;
using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;
public static partial class ScriptReferenceRuntime
{

    private static T ReadFixedRaw<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset)
        where T : unmanaged
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        T value = cache.ReadFixed<T>(fieldId, offset, Unsafe.SizeOf<T>());
        RequireExactSourceAttachment(source, attachment);
        return value;
    }

    public static void WriteFixedValue<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        T value,
        byte serializedTypeTag)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireScriptThread();
        ValidateFixedValueType<T>(serializedTypeTag);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        cache.WriteFixed(fieldId, offset, Unsafe.SizeOf<T>(), value);
        RequireExactSourceAttachment(source, attachment);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void WriteFixedValueBoxed(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        object? value,
        byte serializedTypeTag,
        Type managedType)
    {
        ArgumentNullException.ThrowIfNull(value);
        ArgumentNullException.ThrowIfNull(managedType);
        object normalized = managedType.IsEnum
            ? Convert.ChangeType(value, Enum.GetUnderlyingType(managedType))
            : value;
        switch (serializedTypeTag)
        {
            case FixedTagF32:
                WriteFixedValue(source, fieldId, offset, (float)normalized, serializedTypeTag);
                break;
            case FixedTagI32:
                WriteFixedValue(source, fieldId, offset, (int)normalized, serializedTypeTag);
                break;
            case FixedTagBool:
                WriteFixedValue(source, fieldId, offset, (bool)normalized, serializedTypeTag);
                break;
            case FixedTagF64:
                WriteFixedValue(source, fieldId, offset, (double)normalized, serializedTypeTag);
                break;
            case FixedTagI64:
                WriteFixedValue(source, fieldId, offset, (long)normalized, serializedTypeTag);
                break;
            case FixedTagI16:
                WriteFixedValue(source, fieldId, offset, (short)normalized, serializedTypeTag);
                break;
            case FixedTagU32:
                WriteFixedValue(source, fieldId, offset, (uint)normalized, serializedTypeTag);
                break;
            case FixedTagU64:
                WriteFixedValue(source, fieldId, offset, (ulong)normalized, serializedTypeTag);
                break;
            case FixedTagVector2:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Vector2)normalized,
                    serializedTypeTag);
                break;
            case FixedTagVector3:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Vector3)normalized,
                    serializedTypeTag);
                break;
            case FixedTagVector4:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Vector4)normalized,
                    serializedTypeTag);
                break;
            case FixedTagQuaternion:
                WriteFixedValue(
                    source,
                    fieldId,
                    offset,
                    (System.Numerics.Quaternion)normalized,
                    serializedTypeTag);
                break;
            case FixedTagU8:
                WriteFixedValue(source, fieldId, offset, (byte)normalized, serializedTypeTag);
                break;
            case FixedTagI8:
                WriteFixedValue(source, fieldId, offset, (sbyte)normalized, serializedTypeTag);
                break;
            case FixedTagU16:
                WriteFixedValue(source, fieldId, offset, (ushort)normalized, serializedTypeTag);
                break;
            case FixedTagChar:
                WriteFixedValue(source, fieldId, offset, (char)normalized, serializedTypeTag);
                break;
            default:
                throw new ArgumentOutOfRangeException(
                    nameof(serializedTypeTag),
                    $"Serialized type tag {serializedTypeTag} cannot be written through boxed fixed storage.");
        }
    }

    public static ulong ReadFixedReferenceId(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset)
    {
        ulong referenceId = ReadFixedRaw<ulong>(source, fieldId, offset);
        if (referenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException(
                $"Fixed reference field contains RID {referenceId}, which exceeds {ReferenceAttachment.MaxReferenceId}.");
        }
        return referenceId;
    }

    internal static byte[] ReadFixedFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        int length)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (length < 0)
            throw new ArgumentOutOfRangeException(nameof(length));
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        byte[] result = cache.ReadFixedBytes(fieldId, offset, length).ToArray();
        RequireExactSourceAttachment(source, attachment);
        return result;
    }

    public static byte[] ReadDynamicFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName)
        => ReadDynamicFieldBytes(source, fieldId, fieldName, resolveReferences: false);

    internal static byte[] ReadDynamicFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        bool resolveReferences)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        ScriptCachedDynamicField field = resolveReferences
            ? cache.DynamicReferenceField(fieldId)
            : cache.DynamicField(fieldId);
        byte[] bytes = field.Bytes.ToArray();
        RequireExactSourceAttachment(source, attachment);
        return bytes;
    }

    public static void WriteDynamicFieldBytes(
        IAcaciaReferenceObject source,
        uint fieldId,
        string fieldName,
        ReadOnlySpan<byte> value)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        cache.WriteDynamic(fieldId, value);
        RequireExactSourceAttachment(source, attachment);
    }


    private static ReferenceAttachment RequireAttached(IAcaciaReferenceObject source)
    {
        ReferenceAttachment attachment = source.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"Reference field storage requires an attached reference object; its current state is {attachment.State}.");
        }
        if (attachment.EntityBits == 0 ||
            attachment.TableOwnerId == 0 ||
            attachment.ReferenceId == 0 ||
            attachment.ReferenceId > ReferenceAttachment.MaxReferenceId ||
            attachment.TypeId == 0 ||
            attachment.LayoutId == 0)
        {
            throw new InvalidOperationException(
                "Reference field storage received an incomplete attached identity.");
        }
        return attachment;
    }

    private static void RequireExactSourceAttachment(
        IAcaciaReferenceObject source,
        ReferenceAttachment expected)
    {
        ReferenceAttachment actual = source.AcaciaReferenceAttachment;
        if (!actual.IsAttached || actual != expected)
        {
            throw new InvalidOperationException(
                "Reference object attachment changed during an exact native field-storage operation.");
        }
    }

    private static void RequireExactScriptSource(
        AcaciaScript source,
        ulong expectedEntityBits,
        ulong expectedScriptTypeId)
    {
        if (source.Entity.Inner.Bits != expectedEntityBits ||
            source.ScriptTypeId != expectedScriptTypeId)
        {
            throw new InvalidOperationException(
                "Script attachment changed during an exact native reference mutation.");
        }
    }

    private static void RequireScriptThread()
    {
        if (!ScriptThread.IsCurrent)
        {
            throw new InvalidOperationException(
                "Script reference fields may only be accessed on the engine's script thread.");
        }
    }

    private static void ValidateFixedValueType<T>(byte serializedTypeTag)
        where T : unmanaged
    {
        if (serializedTypeTag == FixedTagReferenceRid)
        {
            throw new InvalidOperationException(
                "RID fields cannot use generic fixed-value access; reads must use the RID helper and writes must use validated reference mutation APIs.");
        }

        int expectedWidth = serializedTypeTag switch
        {
            FixedTagBool or FixedTagU8 or FixedTagI8 => 1,
            FixedTagI16 or FixedTagU16 or FixedTagChar => 2,
            FixedTagF32 or FixedTagI32 or FixedTagU32 => 4,
            FixedTagF64 or FixedTagI64 or FixedTagU64 or FixedTagVector2 => 8,
            FixedTagVector3 => 12,
            FixedTagVector4 or
                FixedTagQuaternion or
                FixedTagAssetReference or
                FixedTagNodeReference => 16,
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} is not a supported fixed value tag."),
        };
        int actualWidth = Unsafe.SizeOf<T>();
        if (actualWidth != expectedWidth)
        {
            throw new InvalidOperationException(
                $"Managed fixed value width {actualWidth} does not match serialized type tag {serializedTypeTag} width {expectedWidth}.");
        }
    }

    internal static void WarnMissingFactoryOnce(ulong typeId, string canonicalTypeName)
    {
        Action<string>? warningSink = null;
        lock (Gate)
        {
            if (MissingFactoryWarnings.Add((typeId, canonicalTypeName)))
                warningSink = WarningSink;
        }

        warningSink?.Invoke(
            $"No managed reference factory is registered for '{canonicalTypeName}' (0x{typeId:X16}); the reference resolves to null.");
    }

    internal static int RegisteredFactoryCount
    {
        get
        {
            lock (Gate)
                return FactoriesById.Count;
        }
    }

    internal static void ResetForTests()
    {
        Reset(resetTestSeams: true);
    }

    internal static void ResetForReload()
    {
        Reset(resetTestSeams: false);
    }

    internal static void SetWarningSinkForTests(Action<string> warningSink)
    {
        ArgumentNullException.ThrowIfNull(warningSink);
        lock (Gate)
            WarningSink = warningSink;
    }

    private static void Reset(bool resetTestSeams)
    {
        lock (Gate)
        {
            FactoriesById.Clear();
            FactoriesByName.Clear();
            MissingFactoryWarnings.Clear();
            if (resetTestSeams)
            {
                WarningSink = static message => Debug.LogWarningAlways(message, "ScriptReference");
            }
        }
    }
}
