using System.ComponentModel;
using System.Text;

namespace Acacia.Engine.Serialization;

/// <summary>
/// Generated script-state serializer used by reload and assembly swaps.
/// Runtime builds require source-generated metadata; no reflection fallback is provided.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static partial class ScriptSerializer
{
    private static readonly List<WeakReference<AcaciaScript>> TrackedInstances = new();
    private static readonly List<GeneratedBinding> GeneratedBindings = new();
    private static readonly Dictionary<string, GeneratedBinding> GeneratedBindingsByModule =
        new(StringComparer.Ordinal);
    private static readonly Dictionary<string, TypeOwnership> GeneratedTypeOwnership =
        new(StringComparer.Ordinal);

    public static void RegisterGeneratedModule(
        string moduleName,
        IReadOnlyList<string> ownedTypeNames,
        Action<AcaciaScript, BinaryWriter> serializePayload,
        Action<AcaciaScript, BinaryReader, int> deserialize,
        Func<AcaciaScript, string?> typeName)
    {
        RuntimeReferenceGuards.RequireName(moduleName, nameof(moduleName));
        ArgumentNullException.ThrowIfNull(ownedTypeNames);
        ArgumentNullException.ThrowIfNull(serializePayload);
        ArgumentNullException.ThrowIfNull(deserialize);
        ArgumentNullException.ThrowIfNull(typeName);

        string[] normalizedTypeNames = new string[ownedTypeNames.Count];
        for (int i = 0; i < ownedTypeNames.Count; i++)
        {
            string candidate = ownedTypeNames[i];
            RuntimeReferenceGuards.RequireName(candidate, nameof(ownedTypeNames));
            normalizedTypeNames[i] = candidate;
        }
        Array.Sort(normalizedTypeNames, StringComparer.Ordinal);
        for (int i = 1; i < normalizedTypeNames.Length; i++)
        {
            if (string.Equals(
                    normalizedTypeNames[i - 1],
                    normalizedTypeNames[i],
                    StringComparison.Ordinal))
            {
                throw new InvalidOperationException(
                    $"Generated script serializer module '{moduleName}' claims script type " +
                    $"'{normalizedTypeNames[i]}' more than once.");
            }
        }

        if (GeneratedBindingsByModule.TryGetValue(moduleName, out GeneratedBinding? existing))
        {
            if (existing.Matches(
                    normalizedTypeNames,
                    serializePayload,
                    deserialize,
                    typeName))
                return;

            throw new InvalidOperationException(
                $"Generated script serializer module '{moduleName}' is already registered with a " +
                "different binding contract.");
        }

        foreach (string ownedTypeName in normalizedTypeNames)
        {
            if (GeneratedTypeOwnership.TryGetValue(
                    ownedTypeName,
                    out TypeOwnership? owner))
            {
                throw new InvalidOperationException(
                    $"Generated script name '{ownedTypeName}' is already accepted by serializer " +
                    $"module '{owner.Binding.ModuleName}' and cannot also be accepted by '{moduleName}'.");
            }
        }
        var binding = new GeneratedBinding(
            moduleName,
            normalizedTypeNames,
            serializePayload,
            deserialize,
            typeName);
        GeneratedBindings.Add(binding);
        GeneratedBindingsByModule.Add(moduleName, binding);
        foreach (string ownedTypeName in normalizedTypeNames)
        {
            GeneratedTypeOwnership.Add(
                ownedTypeName,
                new TypeOwnership(binding, ownedTypeName));
        }
    }

    /// <summary>Register an instance for reload tracking.</summary>
    public static void Track(AcaciaScript instance)
    {
        ArgumentNullException.ThrowIfNull(instance);
        foreach (WeakReference<AcaciaScript> weakReference in TrackedInstances)
        {
            if (weakReference.TryGetTarget(out AcaciaScript? tracked) &&
                ReferenceEquals(tracked, instance))
            {
                return;
            }
        }
        TrackedInstances.Add(new WeakReference<AcaciaScript>(instance));
    }

    internal static void Untrack(AcaciaScript instance)
    {
        ArgumentNullException.ThrowIfNull(instance);
        TrackedInstances.RemoveAll(weakReference =>
            !weakReference.TryGetTarget(out AcaciaScript? tracked) ||
            ReferenceEquals(tracked, instance));
    }

    /// <summary>Prepare for reload by removing dead references.</summary>
    public static void PrepareForReload()
    {
        TrackedInstances.RemoveAll(wr => !wr.TryGetTarget(out _));
    }

    /// <summary>Serialize all tracked instances to a byte array.</summary>
    public static byte[] SerializeAll()
    {
        var snapshot = TrackedInstances.ToArray();
        var liveInstances = new List<AcaciaScript>(snapshot.Length);
        foreach (var wr in snapshot)
        {
            if (wr.TryGetTarget(out AcaciaScript? instance))
                liveInstances.Add(instance);
        }

        using var ms = new MemoryStream();
        using var writer = new BinaryWriter(ms, RuntimeReferenceGuards.StrictUtf8);
        writer.Write(liveInstances.Count);
        if (liveInstances.Count == 0)
            return ms.ToArray();

        EnsureGeneratedSerializerRegistered();

        var serializationTargets = new List<SerializationTarget>(liveInstances.Count);
        var keys = new HashSet<InstanceKey>();
        foreach (AcaciaScript instance in liveInstances)
        {
            GeneratedBinding binding = ResolveBinding(instance, out string typeName);
            InstanceKey key = CreateTrackedInstanceKey(instance, typeName);
            if (!keys.Add(key))
            {
                throw new InvalidOperationException(
                    $"Tracked scripts contain an ambiguous reload key {FormatKey(key)}.");
            }
            serializationTargets.Add(new SerializationTarget(instance, binding, key));
        }

        foreach (SerializationTarget target in serializationTargets)
        {
            writer.Write(target.Key.EntityBits);
            writer.Write(target.Key.CanonicalTypeName);
            target.Binding.SerializePayload(target.Instance, writer);
        }

        return ms.ToArray();
    }

    /// <summary>Deserialize and restore field values into tracked instances.</summary>
    public static void DeserializeAll(ReadOnlySpan<byte> data)
    {
        if (data.Length == 0)
            return;

        byte[] snapshotBytes = data.ToArray();
        try
        {
            using var ms = new MemoryStream(snapshotBytes, writable: false);
            using var reader = new BinaryReader(ms, RuntimeReferenceGuards.StrictUtf8);

            int count = reader.ReadInt32();
            if (count < 0)
                throw new InvalidDataException("Script reload snapshot has a negative instance count.");
            if (count == 0)
            {
                if (ms.Position != ms.Length)
                    throw new InvalidDataException("Script reload snapshot contains trailing bytes.");
                if (!HasLiveTrackedInstances())
                    return;
            }

            EnsureGeneratedSerializerRegistered();

            var records = new List<SnapshotRecord>();
            var snapshotKeys = new HashSet<InstanceKey>();
            for (int i = 0; i < count; i++)
            {
                SnapshotRecord record = ReadSnapshotRecord(reader, snapshotBytes);
                if (!snapshotKeys.Add(record.Key))
                {
                    throw new InvalidDataException(
                        $"Script reload snapshot contains duplicate key {FormatKey(record.Key)}.");
                }
                records.Add(record);
            }

            if (ms.Position != ms.Length)
                throw new InvalidDataException("Script reload snapshot contains trailing bytes.");

            Dictionary<InstanceKey, TrackedTarget> targets = BuildTrackedTargetMap();
            var applications = new List<(SnapshotRecord Record, AcaciaScript Target)>(records.Count);
            foreach (SnapshotRecord record in records)
            {
                if (!targets.TryGetValue(record.Key, out TrackedTarget? target))
                {
                    throw new InvalidDataException(
                        $"Script reload snapshot key {FormatKey(record.Key)} has no tracked target.");
                }
                if (!ReferenceEquals(record.Binding, target.Binding))
                {
                    throw new InvalidDataException(
                        $"Script reload snapshot key {FormatKey(record.Key)} resolves to a different serializer module.");
                }
                applications.Add((record, target.Instance));
            }

            foreach (InstanceKey targetKey in targets.Keys)
            {
                if (!snapshotKeys.Contains(targetKey))
                {
                    throw new InvalidDataException(
                        $"Tracked reload target {FormatKey(targetKey)} is missing from the script reload snapshot.");
                }
            }

            var rollbackPayloads = new List<byte[]>(applications.Count);
            foreach ((SnapshotRecord record, AcaciaScript target) in applications)
            {
                rollbackPayloads.Add(CaptureRollbackPayload(
                    record.Binding,
                    target,
                    record.Key));
            }

            try
            {
                foreach ((SnapshotRecord record, AcaciaScript target) in applications)
                {
                    ApplyPayload(
                        record.Binding,
                        target,
                        record.FieldCount,
                        record.FieldPayload,
                        record.Key);
                }
            }
            catch (Exception applyError)
            {
                var rollbackErrors = new List<Exception>();
                for (int i = applications.Count - 1; i >= 0; i--)
                {
                    (SnapshotRecord record, AcaciaScript target) = applications[i];
                    try
                    {
                        RestoreRollbackPayload(
                            record.Binding,
                            target,
                            rollbackPayloads[i],
                            record.Key);
                    }
                    catch (Exception rollbackError)
                    {
                        rollbackErrors.Add(rollbackError);
                    }
                }
                if (rollbackErrors.Count != 0)
                {
                    rollbackErrors.Insert(0, applyError);
                    throw new InvalidOperationException(
                        "Script reload deserialization failed and its field rollback was incomplete.",
                        new AggregateException(rollbackErrors));
                }
                throw;
            }
        }
        catch (EndOfStreamException error)
        {
            throw new InvalidDataException(
                "Script reload snapshot ended before its declared contents were complete.",
                error);
        }
        catch (DecoderFallbackException error)
        {
            throw new InvalidDataException("Script reload snapshot contains invalid UTF-8.", error);
        }
    }

    /// <summary>Complete the reload cycle by clearing tracked instances.</summary>
    public static void CompleteReload()
    {
        TrackedInstances.Clear();
    }

    /// <summary>
    /// The loaded asset a script field's reload value names, or null when the value is
    /// empty or no such asset is loaded. Generated script codecs read bare asset fields with it.
    /// </summary>
    public static TAsset? LoadedAsset<TAsset>(object value) where TAsset : Asset =>
        Assets.TryGetLoaded(DataValueReader.ToAssetRef<TAsset>(value), out TAsset? asset) ? asset : null;

    internal static void ClearGeneratedBindings()
    {
        TrackedInstances.Clear();
        GeneratedBindings.Clear();
        GeneratedBindingsByModule.Clear();
        GeneratedTypeOwnership.Clear();
    }

    internal static bool TryGetGeneratedTypeName(
        AcaciaScript instance,
        out string? typeName)
    {
        ArgumentNullException.ThrowIfNull(instance);
        if (TryResolveBinding(instance, out _, out string? resolvedTypeName) &&
            resolvedTypeName != null)
        {
            typeName = resolvedTypeName;
            return true;
        }

        typeName = null;
        return false;
    }

    private static SnapshotRecord ReadSnapshotRecord(
        BinaryReader reader,
        byte[] snapshotBytes)
    {
        ulong entityBits = reader.ReadUInt64();
        if (entityBits == 0)
            throw new InvalidDataException("Script reload snapshot contains an empty entity identity.");

        string typeName = reader.ReadString();
        if (string.IsNullOrWhiteSpace(typeName))
            throw new InvalidDataException("Script reload snapshot contains an empty script type name.");
        int fieldCount = reader.ReadInt32();
        if (fieldCount < 0)
            throw new InvalidDataException($"Script reload snapshot for '{typeName}' has a negative field count.");

        if (!GeneratedTypeOwnership.TryGetValue(typeName, out TypeOwnership? ownership))
        {
            throw new InvalidDataException(
                $"Script reload snapshot type '{typeName}' is not owned by a generated serializer module.");
        }

        long fieldsStart = reader.BaseStream.Position;
        ValidateFieldPayload(reader, fieldCount);
        long fieldsEnd = reader.BaseStream.Position;
        int payloadLength = checked((int)(fieldsEnd - fieldsStart));
        byte[] fieldPayload = snapshotBytes
            .AsSpan(checked((int)fieldsStart), payloadLength)
            .ToArray();

        return new SnapshotRecord(
            new InstanceKey(ownership.CanonicalTypeName, entityBits),
            ownership.Binding,
            fieldCount,
            fieldPayload);
    }

    private static Dictionary<InstanceKey, TrackedTarget> BuildTrackedTargetMap()
    {
        var targets = new Dictionary<InstanceKey, TrackedTarget>();
        foreach (WeakReference<AcaciaScript> weakReference in TrackedInstances)
        {
            if (!weakReference.TryGetTarget(out AcaciaScript? instance))
                continue;

            GeneratedBinding binding = ResolveBinding(instance, out string typeName);
            InstanceKey key = CreateTrackedInstanceKey(instance, typeName);
            if (!targets.TryAdd(key, new TrackedTarget(instance, binding)))
            {
                throw new InvalidOperationException(
                    $"Tracked scripts contain an ambiguous reload key {FormatKey(key)}.");
            }
        }

        return targets;
    }

    private static void ValidateFieldPayload(BinaryReader reader, int fieldCount)
    {
        for (int i = 0; i < fieldCount; i++)
        {
            string fieldName = reader.ReadString();
            if (string.IsNullOrWhiteSpace(fieldName))
                throw new InvalidDataException("Script reload snapshot contains an empty field name.");
            int payloadLength = reader.ReadInt32();
            if (payloadLength < 0)
                throw new InvalidDataException($"Script reload field '{fieldName}' has a negative payload length.");
            if (payloadLength == 0)
                continue;

            long remaining = reader.BaseStream.Length - reader.BaseStream.Position;
            if (payloadLength > remaining)
                throw new InvalidDataException($"Script reload field '{fieldName}' ended before its payload was complete.");
            reader.BaseStream.Position += payloadLength;
        }
    }

    private static byte[] CaptureRollbackPayload(
        GeneratedBinding binding,
        AcaciaScript target,
        InstanceKey key)
    {
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(
            stream,
            RuntimeReferenceGuards.StrictUtf8,
            leaveOpen: true))
        {
            binding.SerializePayload(target, writer);
        }

        byte[] payload = stream.ToArray();
        using var validationStream = new MemoryStream(payload, writable: false);
        using var reader = new BinaryReader(
            validationStream,
            RuntimeReferenceGuards.StrictUtf8);
        int fieldCount = reader.ReadInt32();
        if (fieldCount < 0)
        {
            throw new InvalidDataException(
                $"Generated serializer module '{binding.ModuleName}' produced a negative field count " +
                $"for {FormatKey(key)}.");
        }
        ValidateFieldPayload(reader, fieldCount);
        if (validationStream.Position != validationStream.Length)
        {
            throw new InvalidDataException(
                $"Generated serializer module '{binding.ModuleName}' produced trailing rollback bytes " +
                $"for {FormatKey(key)}.");
        }
        return payload;
    }

    private static void RestoreRollbackPayload(
        GeneratedBinding binding,
        AcaciaScript target,
        byte[] payload,
        InstanceKey key)
    {
        using var stream = new MemoryStream(payload, writable: false);
        using var reader = new BinaryReader(stream, RuntimeReferenceGuards.StrictUtf8);
        int fieldCount = reader.ReadInt32();
        ApplyPayload(binding, target, fieldCount, reader, stream, key);
    }

    private static void ApplyPayload(
        GeneratedBinding binding,
        AcaciaScript target,
        int fieldCount,
        byte[] payload,
        InstanceKey key)
    {
        using var stream = new MemoryStream(payload, writable: false);
        using var reader = new BinaryReader(stream, RuntimeReferenceGuards.StrictUtf8);
        ApplyPayload(binding, target, fieldCount, reader, stream, key);
    }

    private static void ApplyPayload(
        GeneratedBinding binding,
        AcaciaScript target,
        int fieldCount,
        BinaryReader reader,
        Stream stream,
        InstanceKey key)
    {
        binding.Deserialize(target, reader, fieldCount);
        if (stream.Position != stream.Length)
        {
            throw new InvalidDataException(
                $"Generated serializer module '{binding.ModuleName}' did not consume the full " +
                $"field payload for {FormatKey(key)}.");
        }
    }

    private static bool HasLiveTrackedInstances()
    {
        foreach (WeakReference<AcaciaScript> weakReference in TrackedInstances)
        {
            if (weakReference.TryGetTarget(out _))
                return true;
        }
        return false;
    }

    private static InstanceKey CreateTrackedInstanceKey(
        AcaciaScript instance,
        string canonicalTypeName)
    {
        ulong entityBits = instance.Entity.Inner.Bits;
        if (entityBits == 0)
        {
            throw new InvalidOperationException(
                $"Tracked script '{canonicalTypeName}' has no entity identity for reload.");
        }
        return new InstanceKey(canonicalTypeName, entityBits);
    }

    private static string FormatKey(InstanceKey key) =>
        $"('{key.CanonicalTypeName}', 0x{key.EntityBits:x16})";

    private static void EnsureGeneratedSerializerRegistered()
    {
        if (GeneratedBindings.Count == 0)
        {
            throw new InvalidOperationException(
                "Generated script serializer is not registered. Build the gameplay assembly with Acacia.SourceGenerator and call GeneratedScriptSerializer.Register() before reload serialization.");
        }
    }

    private static GeneratedBinding ResolveBinding(
        AcaciaScript instance,
        out string typeName)
    {
        if (TryResolveBinding(
                instance,
                out GeneratedBinding? binding,
                out string? resolvedTypeName) &&
            binding != null &&
            resolvedTypeName != null)
        {
            typeName = resolvedTypeName;
            return binding;
        }

        throw new InvalidOperationException(
            $"Script type '{instance.GetType().FullName}' is missing from every generated serializer module.");
    }

    private static bool TryResolveBinding(
        AcaciaScript instance,
        out GeneratedBinding? binding,
        out string? typeName)
    {
        binding = null;
        typeName = null;
        foreach (GeneratedBinding candidateBinding in GeneratedBindings)
        {
            string? candidateTypeName = candidateBinding.TypeName(instance);
            if (candidateTypeName == null)
                continue;

            ValidateBindingTypeName(candidateBinding, candidateTypeName);
            if (binding != null)
            {
                throw new InvalidOperationException(
                    $"Script instance '{instance.GetType().FullName}' is claimed by serializer modules " +
                    $"'{binding.ModuleName}' as '{typeName}' and '{candidateBinding.ModuleName}' as " +
                    $"'{candidateTypeName}'.");
            }

            binding = candidateBinding;
            typeName = candidateTypeName;
        }

        return binding != null;
    }

    private static void ValidateBindingTypeName(
        GeneratedBinding binding,
        string typeName)
    {
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
        if (!GeneratedTypeOwnership.TryGetValue(
                typeName,
                out TypeOwnership? ownership) ||
            !ReferenceEquals(ownership.Binding, binding) ||
            !string.Equals(
                ownership.CanonicalTypeName,
                typeName,
                StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Generated serializer module '{binding.ModuleName}' reported unowned script type " +
                $"'{typeName}'.");
        }
    }

}
