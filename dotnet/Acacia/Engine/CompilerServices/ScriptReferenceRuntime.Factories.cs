using System.Buffers.Binary;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using Acacia.Engine.Serialization;
using static Acacia.Engine.Serialization.ScriptReferenceWireEncoding;

namespace Acacia.Engine.CompilerServices;

public static partial class ScriptReferenceRuntime
{
    private static ScriptCollectionCodec<T> CreateCollectionRoleCodec<T>(
        byte tag,
        Func<T, byte[]>? encode,
        Func<byte[], T>? decode,
        bool isHashRole
    ) =>
        tag == FixedTagReferenceRid
            ? encode is null && decode is null
                ? ScriptCollectionCodec<T>.CreateReferenceRid()
                : throw new InvalidOperationException(
                    "A direct RID collection role cannot carry aggregate codec delegates."
                )
            : AcaciaScript.CreateCollectionRoleCodec(tag, encode, decode, isHashRole);

    private sealed class FactoryEntry
    {
        internal ulong TypeId { get; }
        internal ulong LayoutFingerprint { get; }
        internal string CanonicalTypeName { get; }
        internal Type ImplementationType { get; }
        internal Func<object> Factory { get; }

        internal FactoryEntry(
            ulong typeId,
            ulong layoutFingerprint,
            string canonicalTypeName,
            Type implementationType,
            Func<object> factory
        )
        {
            TypeId = typeId;
            LayoutFingerprint = layoutFingerprint;
            CanonicalTypeName = canonicalTypeName;
            ImplementationType = implementationType;
            Factory = factory;
        }
    }

    private static readonly object Gate = new();
    private static readonly Dictionary<ulong, FactoryEntry> FactoriesById = new();
    private static readonly Dictionary<string, FactoryEntry> FactoriesByName = new(StringComparer.Ordinal);
    private static readonly HashSet<(ulong TypeId, string CanonicalTypeName)> MissingFactoryWarnings = new();
    private static Action<string> _warningSink = static message => Debug.LogWarningAlways(message, "ScriptReference");

    /// <summary>
    /// Registers the factory for the reference implementation <typeparamref name="TImplementation"/>.
    /// Every assembly that stores the implementation registers it, so registering the same
    /// implementation again with the same identity and layout keeps the first factory; another
    /// implementation under a registered type id or name is an error that names both.
    /// </summary>
    public static void RegisterFactory<TImplementation>(
        ulong typeId,
        ulong layoutFingerprint,
        string canonicalTypeName,
        Func<object> factory
    )
        where TImplementation : class
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(
                nameof(typeId),
                "A reference factory needs a non-zero canonical type ID."
            );
        if (layoutFingerprint == 0)
            throw new ArgumentOutOfRangeException(
                nameof(layoutFingerprint),
                "A reference factory needs a non-zero woven layout fingerprint."
            );
        ArgumentException.ThrowIfNullOrWhiteSpace(canonicalTypeName);
        ArgumentNullException.ThrowIfNull(factory);

        lock (Gate)
        {
            bool hasId = FactoriesById.TryGetValue(typeId, out FactoryEntry? byId);
            bool hasName = FactoriesByName.TryGetValue(canonicalTypeName, out FactoryEntry? byName);
            if (!hasId && !hasName)
            {
                var entry = new FactoryEntry(
                    typeId,
                    layoutFingerprint,
                    canonicalTypeName,
                    typeof(TImplementation),
                    factory
                );
                FactoriesById.Add(typeId, entry);
                FactoriesByName.Add(canonicalTypeName, entry);
                return;
            }

            FactoryEntry registered = (byId ?? byName)!;
            if (registered.ImplementationType != typeof(TImplementation))
            {
                throw new InvalidOperationException(
                    $"Reference type ID 0x{typeId:X16} ('{canonicalTypeName}') cannot register "
                        + $"{DescribeImplementation(typeof(TImplementation))}: type ID 0x{registered.TypeId:X16} "
                        + $"('{registered.CanonicalTypeName}') is already registered for "
                        + $"{DescribeImplementation(registered.ImplementationType)}."
                );
            }
            if (!hasId || !hasName || !ReferenceEquals(byId, byName))
            {
                throw new InvalidOperationException(
                    $"Reference factory registration conflicts for type ID 0x{typeId:X16} and canonical name "
                        + $"'{canonicalTypeName}'."
                );
            }
            if (registered.LayoutFingerprint != layoutFingerprint)
            {
                throw new InvalidOperationException(
                    $"Reference factory registration for type ID 0x{typeId:X16} and canonical name '{canonicalTypeName}"
                        + "' "
                        + $"has layout 0x{layoutFingerprint:X16}, but "
                        + $"{DescribeImplementation(registered.ImplementationType)} "
                        + $"is registered with layout 0x{registered.LayoutFingerprint:X16}."
                );
            }
        }
    }

    private static string DescribeImplementation(Type type) =>
        $"'{type.FullName}' from assembly '{type.Assembly.GetName().Name}'";

    internal static ReferenceFactoryResult Create(ulong typeId, string canonicalTypeName)
    {
        if (typeId == 0)
            throw new ArgumentOutOfRangeException(
                nameof(typeId),
                "A reference lookup needs a non-zero canonical type ID."
            );
        ArgumentException.ThrowIfNullOrWhiteSpace(canonicalTypeName);

        FactoryEntry? entry;
        lock (Gate)
        {
            bool hasId = FactoriesById.TryGetValue(typeId, out FactoryEntry? byId);
            bool hasName = FactoriesByName.TryGetValue(canonicalTypeName, out FactoryEntry? byName);
            if (!hasId && !hasName)
                return ReferenceFactoryResult.Missing();
            if (!hasId || !hasName || !ReferenceEquals(byId, byName))
            {
                throw new InvalidOperationException(
                    $"Reference factory lookup did not exactly match type ID 0x{typeId:X16} and canonical name "
                        + $"'{canonicalTypeName}'."
                );
            }
            entry = byId;
        }

        object? created = entry!.Factory();
        if (created is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                $"Reference factory for '{entry.CanonicalTypeName}' (0x{entry.TypeId:X16}) returned an object that "
                    + $"does not implement {nameof(IAcaciaReferenceObject)}."
            );
        }
        if (
            reference.AcaciaReferenceTypeId.Value != entry.TypeId
            || reference.AcaciaReferenceLayoutId.Value != entry.LayoutFingerprint
        )
        {
            throw new InvalidOperationException(
                $"Reference factory for '{entry.CanonicalTypeName}' returned woven identity "
                    + $"0x{reference.AcaciaReferenceTypeId.Value:X16}/0x{reference.AcaciaReferenceLayoutId.Value:X16}, "
                    + $"but registration requires 0x{entry.TypeId:X16}/0x{entry.LayoutFingerprint:X16}."
            );
        }
        return ReferenceFactoryResult.Created(reference);
    }

    public static T? ReadReferenceField<T>(IAcaciaReferenceObject source, uint fieldId, int offset, string storageName)
        where T : class
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache
            .For(ReferenceOwner(source, attachment))
            .PrepareReferenceOperationTarget();
        ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            cache.ReadFixedBytes(fieldId, offset, sizeof(ulong))
        );
        if (referenceId > ReferenceAttachment.MaxReferenceId)
            throw new InvalidDataException($"Fixed field '{storageName}' contains invalid RID {referenceId}.");
        if (
            !cache.TryGetResolvedReference(
                fieldId,
                ScriptResolvedReferenceRole.Fixed,
                checked((uint)offset),
                out ScriptResolvedReferenceValue? resolvedValue,
                out ScriptOwnerCache resolvedCache
            )
        )
        {
            if (referenceId == 0)
                return null;
            throw new InvalidDataException(
                $"FETCH omitted resolved-reference metadata for fixed field '{storageName}'."
            );
        }
        IAcaciaReferenceObject? resolved = ScriptReferenceHandleRegistry.Resolve(resolvedCache, resolvedValue!, Create);
        if (resolved is null)
            return null;
        if (ReadReferenceValue(resolved) is T typed)
            return typed;
        throw new InvalidOperationException(
            "Native reference contract validation returned a managed object incompatible with serialized field "
                + $"'{storageName}'."
        );
    }

    public static void WriteReferenceField<T>(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        string storageName,
        T? value
    )
        where T : class
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache
            .For(ReferenceOwner(source, attachment))
            .PrepareReferenceOperationTarget();
        ulong expectedPreviousReferenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            cache.ReadFixedBytes(fieldId, offset, sizeof(ulong))
        );
        var writer = new ScriptReferenceMutationWriter(attachment.Entity.Bits, attachment.TableOwnerId.Value);
        writer.AddReferencePatch(fieldId, storageName, offset, expectedPreviousReferenceId, value);
        _ = SubmitCapturedMutation(source, writer.Finish());
    }

    private static ScriptOwnerKey ReferenceOwner(IAcaciaReferenceObject source, ReferenceAttachment attachment)
    {
        if (
            source.AcaciaReferenceTypeId.Value != attachment.TypeId.Value
            || source.AcaciaReferenceLayoutId.Value != attachment.LayoutId.Value
        )
        {
            throw new InvalidOperationException("Reference object woven identity does not match its attachment.");
        }
        return new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            attachment.Entity.Bits,
            attachment.TypeId.Value,
            attachment.LayoutId.Value,
            attachment.TableOwnerId.Value,
            attachment.ReferenceId.Value
        );
    }

    internal static void WriteScriptReferenceField(
        AcaciaScript source,
        uint fieldId,
        int offset,
        string storageName,
        ulong expectedPreviousReferenceId,
        object? value
    )
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(storageName);
        ulong entityBits = source.Entity.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId: 0);
        writer.AddReferencePatch(fieldId, storageName, offset, expectedPreviousReferenceId, value);
        _ = SubmitCapturedMutation(source, writer.Finish());
    }

    internal static ulong SubmitCapturedMutation(
        IAcaciaReferenceObject source,
        ScriptReferenceCapturedMutation mutation
    )
    {
        ArgumentNullException.ThrowIfNull(source);
        RequireScriptThread();
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerKey owner = ReferenceOwner(source, attachment);
        RequireExactSourceAttachment(source, attachment);
        ulong tableOwnerId = ScriptReferenceTransaction.Execute(owner, mutation);
        RequireExactSourceAttachment(source, attachment);
        return tableOwnerId;
    }

    internal static ulong SubmitCapturedMutation(AcaciaScript source, ScriptReferenceCapturedMutation mutation)
    {
        ArgumentNullException.ThrowIfNull(source);
        RequireScriptThread();
        ulong entityBits = source.Entity.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        ScriptOwnerKey owner = source.PacketOwnerKey;
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        ulong tableOwnerId = ScriptReferenceTransaction.Execute(owner, mutation);
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        return tableOwnerId;
    }

    internal static byte[] ReadScriptMutationFieldBytes(AcaciaScript source, uint fieldId, string fieldName)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireScriptThread();
        ulong entityBits = source.Entity.Bits;
        ulong scriptTypeId = source.ScriptTypeId;
        if (entityBits == 0)
            throw new InvalidOperationException("A script mutation-field read requires an attached entity.");
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        byte[] bytes = source.OwnerCache.DynamicField(fieldId).Bytes.ToArray();
        RequireExactScriptSource(source, entityBits, scriptTypeId);
        return bytes;
    }

    public static T ReadFixedValue<T>(IAcaciaReferenceObject source, uint fieldId, int offset, byte serializedTypeTag)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(source);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireScriptThread();
        ValidateFixedValueType<T>(serializedTypeTag);
        ReferenceAttachment attachment = RequireAttached(source);
        ScriptOwnerCache cache = ScriptOwnerCache.For(ReferenceOwner(source, attachment));
        T value = cache.ReadFixed<T>(fieldId, offset, Unsafe.SizeOf<T>());
        RequireExactSourceAttachment(source, attachment);
        return value;
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static object ReadFixedValueBoxed(
        IAcaciaReferenceObject source,
        uint fieldId,
        int offset,
        byte serializedTypeTag,
        Type managedType
    )
    {
        ArgumentNullException.ThrowIfNull(managedType);
        object value = serializedTypeTag switch
        {
            FixedTagF32 => ReadFixedValue<float>(source, fieldId, offset, serializedTypeTag),
            FixedTagI32 => ReadFixedValue<int>(source, fieldId, offset, serializedTypeTag),
            FixedTagBool => ReadFixedValue<bool>(source, fieldId, offset, serializedTypeTag),
            FixedTagF64 => ReadFixedValue<double>(source, fieldId, offset, serializedTypeTag),
            FixedTagI64 => ReadFixedValue<long>(source, fieldId, offset, serializedTypeTag),
            FixedTagI16 => ReadFixedValue<short>(source, fieldId, offset, serializedTypeTag),
            FixedTagU32 => ReadFixedValue<uint>(source, fieldId, offset, serializedTypeTag),
            FixedTagU64 => ReadFixedValue<ulong>(source, fieldId, offset, serializedTypeTag),
            FixedTagVector2 => ReadFixedValue<System.Numerics.Vector2>(source, fieldId, offset, serializedTypeTag),
            FixedTagVector3 => ReadFixedValue<System.Numerics.Vector3>(source, fieldId, offset, serializedTypeTag),
            FixedTagVector4 => ReadFixedValue<System.Numerics.Vector4>(source, fieldId, offset, serializedTypeTag),
            FixedTagQuaternion => ReadFixedValue<System.Numerics.Quaternion>(
                source,
                fieldId,
                offset,
                serializedTypeTag
            ),
            FixedTagU8 => ReadFixedValue<byte>(source, fieldId, offset, serializedTypeTag),
            FixedTagI8 => ReadFixedValue<sbyte>(source, fieldId, offset, serializedTypeTag),
            FixedTagU16 => ReadFixedValue<ushort>(source, fieldId, offset, serializedTypeTag),
            FixedTagChar => ReadFixedValue<char>(source, fieldId, offset, serializedTypeTag),
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} cannot be read through boxed fixed storage."
            ),
        };
        return managedType.IsEnum ? Enum.ToObject(managedType, value)
            : U32MaskFields.IsMaskType(managedType) ? U32MaskFields.FromBits(managedType, (uint)value)
            : value;
    }
}
