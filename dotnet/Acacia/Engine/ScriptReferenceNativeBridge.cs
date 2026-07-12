using System.Text;

namespace Acacia.Engine;

internal enum ScriptReferenceOwnerKind : byte
{
    Script = 0,
    Reference = 1,
}

internal readonly record struct ScriptReferenceResolveRequest(
    ulong EntityBits,
    ScriptReferenceOwnerKind SourceOwnerKind,
    ulong SourceOwnerTypeId,
    ulong SourceTableOwnerId,
    ulong SourceReferenceId,
    string FieldName,
    ReferenceFieldRole Role,
    string? AggregatePath,
    ulong TargetReferenceId);

internal readonly record struct ScriptReferenceResolvedView(
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong ConcreteTypeId,
    ulong LayoutId,
    ulong GcHandle,
    string? CanonicalTypeName)
{
    internal bool IsZero =>
        TableOwnerId == 0 &&
        ReferenceId == 0 &&
        ConcreteTypeId == 0 &&
        LayoutId == 0 &&
        GcHandle == 0 &&
        CanonicalTypeName is null;
}

internal readonly record struct ScriptReferenceFixedBlobView(
    IntPtr Base,
    int Length,
    ulong Revision);

internal readonly record struct ScriptReferenceMutationSource(
    ulong EntityBits,
    ScriptReferenceOwnerKind OwnerKind,
    ulong OwnerTypeId,
    ulong TableOwnerId,
    ulong ReferenceId);

internal readonly record struct ScriptReferenceAdoptedIdentity(
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong ConcreteTypeId,
    ulong LayoutId);

internal readonly record struct ScriptReferenceCollectedIdentity(
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong ConcreteTypeId,
    ulong LayoutId,
    ulong GcHandle);

internal readonly record struct ScriptReferenceMutationToken(
    ulong TableOwnerId,
    ulong PostRevision,
    ulong SourceOwnerTypeId,
    ulong SourceReferenceId,
    ulong PrePayloadFingerprintLow,
    ulong PrePayloadFingerprintHigh,
    ulong PostPayloadFingerprintLow,
    ulong PostPayloadFingerprintHigh,
    ulong FirstReferenceId,
    uint NodeCount,
    ScriptReferenceOwnerKind SourceOwnerKind,
    uint Flags);

internal sealed record ScriptReferenceMutationResult(
    ScriptReferenceMutationToken Token,
    ScriptReferenceAdoptedIdentity[] Adopted);

internal interface IScriptReferenceNativeBridge
{
    string? TakeLastErrorDetail();

    StatusCode Resolve(
        ScriptReferenceResolveRequest request,
        out ScriptReferenceResolvedView view);

    StatusCode TryInstallGcHandle(
        ulong entityBits,
        ScriptReferenceResolvedView view,
        ulong candidateGcHandle,
        out ulong winnerGcHandle);

    StatusCode GetScriptMutationField(
        ulong entityBits,
        ulong scriptTypeId,
        string fieldName,
        byte[]? destination,
        out int requiredLength);

    StatusCode GetTableRevision(
        ulong entityBits,
        ulong tableOwnerId,
        out ulong revision);

    StatusCode GetFixedBlob(
        ReferenceAttachment attachment,
        out ScriptReferenceFixedBlobView view);

    StatusCode GetDynamicField(
        ReferenceAttachment attachment,
        string fieldName,
        byte[]? destination,
        out int requiredLength);

    StatusCode SetDynamicField(
        ReferenceAttachment attachment,
        string fieldName,
        ReadOnlySpan<byte> value);

    StatusCode ApplyMutation(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        out ScriptReferenceMutationResult? result);

    StatusCode RollbackMutation(
        ScriptReferenceMutationSource source,
        ScriptReferenceCapturedMutation mutation,
        ScriptReferenceMutationToken token,
        out ScriptReferenceCollectedIdentity[] collected);

    StatusCode Collect(
        ulong entityBits,
        ulong tableOwnerId,
        out ScriptReferenceCollectedIdentity[] collected);
}

internal sealed partial class FfiScriptReferenceNativeBridge : IScriptReferenceNativeBridge
{
    private static readonly UTF8Encoding StrictUtf8 = new(false, true);

    internal static FfiScriptReferenceNativeBridge Instance { get; } = new();

    private FfiScriptReferenceNativeBridge()
    {
    }

    public string? TakeLastErrorDetail() => NativeErrors.TakeLastError();

    public unsafe StatusCode Resolve(
        ScriptReferenceResolveRequest request,
        out ScriptReferenceResolvedView view)
    {
        view = default;
        byte[] fieldNameBytes = Encode(request.FieldName, nameof(request.FieldName));
        byte[]? aggregatePathBytes = request.AggregatePath is null
            ? null
            : Encode(request.AggregatePath, nameof(request.AggregatePath));
        FfiScriptReferenceView nativeView = default;

        StatusCode status;
        fixed (byte* fieldNamePtr = fieldNameBytes)
        fixed (byte* aggregatePathPtr = aggregatePathBytes)
        {
            status = NativeMethods.acacia_script_reference_resolve(
                new Entity { Bits = request.EntityBits },
                (byte)request.SourceOwnerKind,
                request.SourceOwnerTypeId,
                request.SourceTableOwnerId,
                request.SourceReferenceId,
                (IntPtr)fieldNamePtr,
                fieldNameBytes.Length,
                (byte)request.Role,
                (IntPtr)aggregatePathPtr,
                aggregatePathBytes?.Length ?? 0,
                request.TargetReferenceId,
                (IntPtr)(&nativeView));
        }

        if (status != StatusCode.Ok)
            return status;

        string? canonicalTypeName = DecodeCanonicalTypeName(nativeView);
        view = new ScriptReferenceResolvedView(
            nativeView.TableOwnerId,
            nativeView.ReferenceId,
            nativeView.ConcreteTypeId,
            nativeView.LayoutId,
            nativeView.GcHandle,
            canonicalTypeName);
        return StatusCode.Ok;
    }

    public unsafe StatusCode TryInstallGcHandle(
        ulong entityBits,
        ScriptReferenceResolvedView view,
        ulong candidateGcHandle,
        out ulong winnerGcHandle)
    {
        winnerGcHandle = 0;
        fixed (ulong* winnerPtr = &winnerGcHandle)
        {
            return NativeMethods.acacia_script_reference_try_install_gc_handle(
                new Entity { Bits = entityBits },
                view.TableOwnerId,
                view.ReferenceId,
                view.ConcreteTypeId,
                view.LayoutId,
                candidateGcHandle,
                (IntPtr)winnerPtr);
        }
    }

    public unsafe StatusCode GetScriptMutationField(
        ulong entityBits,
        ulong scriptTypeId,
        string fieldName,
        byte[]? destination,
        out int requiredLength)
    {
        requiredLength = 0;
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        byte[] fieldNameBytes = Encode(fieldName, nameof(fieldName));
        fixed (byte* fieldNamePtr = fieldNameBytes)
        fixed (byte* destinationPtr = destination)
        fixed (int* requiredLengthPtr = &requiredLength)
        {
            return NativeMethods.acacia_script_reference_get_script_mutation_field(
                new Entity { Bits = entityBits },
                scriptTypeId,
                (IntPtr)fieldNamePtr,
                fieldNameBytes.Length,
                destination is null || destination.Length == 0
                    ? IntPtr.Zero
                    : (IntPtr)destinationPtr,
                destination?.Length ?? 0,
                (IntPtr)requiredLengthPtr);
        }
    }

    public unsafe StatusCode GetTableRevision(
        ulong entityBits,
        ulong tableOwnerId,
        out ulong revision)
    {
        revision = 0;
        fixed (ulong* revisionPtr = &revision)
        {
            return NativeMethods.acacia_script_reference_get_table_revision(
                new Entity { Bits = entityBits },
                tableOwnerId,
                (IntPtr)revisionPtr);
        }
    }

    public unsafe StatusCode GetFixedBlob(
        ReferenceAttachment attachment,
        out ScriptReferenceFixedBlobView view)
    {
        view = default;
        FfiScriptReferenceBlobView nativeView = default;
        StatusCode status = NativeMethods.acacia_script_reference_get_blob_ptr(
            new Entity { Bits = attachment.EntityBits },
            attachment.TableOwnerId,
            attachment.ReferenceId,
            attachment.TypeId,
            attachment.LayoutId,
            (IntPtr)(&nativeView));
        if (status != StatusCode.Ok)
            return status;

        view = new ScriptReferenceFixedBlobView(
            nativeView.Base,
            checked((int)nativeView.Len),
            nativeView.Revision);
        return StatusCode.Ok;
    }

    public unsafe StatusCode GetDynamicField(
        ReferenceAttachment attachment,
        string fieldName,
        byte[]? destination,
        out int requiredLength)
    {
        requiredLength = 0;
        byte[] fieldNameBytes = Encode(fieldName, nameof(fieldName));
        fixed (byte* fieldNamePtr = fieldNameBytes)
        fixed (byte* destinationPtr = destination)
        fixed (int* requiredLengthPtr = &requiredLength)
        {
            return NativeMethods.acacia_script_reference_get_dynamic_field(
                new Entity { Bits = attachment.EntityBits },
                attachment.TableOwnerId,
                attachment.ReferenceId,
                attachment.TypeId,
                attachment.LayoutId,
                (IntPtr)fieldNamePtr,
                fieldNameBytes.Length,
                destination is null ? IntPtr.Zero : (IntPtr)destinationPtr,
                destination?.Length ?? 0,
                (IntPtr)requiredLengthPtr);
        }
    }

    public unsafe StatusCode SetDynamicField(
        ReferenceAttachment attachment,
        string fieldName,
        ReadOnlySpan<byte> value)
    {
        byte[] fieldNameBytes = Encode(fieldName, nameof(fieldName));
        fixed (byte* fieldNamePtr = fieldNameBytes)
        fixed (byte* valuePtr = value)
        {
            return NativeMethods.acacia_script_reference_set_dynamic_field(
                new Entity { Bits = attachment.EntityBits },
                attachment.TableOwnerId,
                attachment.ReferenceId,
                attachment.TypeId,
                attachment.LayoutId,
                (IntPtr)fieldNamePtr,
                fieldNameBytes.Length,
                value.IsEmpty ? IntPtr.Zero : (IntPtr)valuePtr,
                value.Length);
        }
    }

    private static byte[] Encode(string value, string parameterName)
    {
        try
        {
            return StrictUtf8.GetBytes(value);
        }
        catch (EncoderFallbackException error)
        {
            throw new ArgumentException("Script reference names must be valid UTF-8.", parameterName, error);
        }
    }

    private static unsafe string? DecodeCanonicalTypeName(FfiScriptReferenceView view)
    {
        if (view.CanonicalTypeNamePtr == IntPtr.Zero)
        {
            if (view.CanonicalTypeNameLen != 0)
            {
                throw new InvalidOperationException(
                    "Native script reference resolution returned a null type-name pointer with a non-zero length.");
            }
            return null;
        }
        if (view.CanonicalTypeNameLen == 0)
        {
            throw new InvalidOperationException(
                "Native script reference resolution returned an empty canonical type name.");
        }

        try
        {
            var bytes = new ReadOnlySpan<byte>(
                (void*)view.CanonicalTypeNamePtr,
                checked((int)view.CanonicalTypeNameLen));
            return StrictUtf8.GetString(bytes);
        }
        catch (Exception error) when (error is DecoderFallbackException or OverflowException)
        {
            throw new InvalidOperationException(
                "Native script reference resolution returned an invalid UTF-8 canonical type name.",
                error);
        }
    }
}
