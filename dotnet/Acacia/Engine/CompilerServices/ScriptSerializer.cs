using System.ComponentModel;
using System.Globalization;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Script state across a gameplay reload. The snapshot is one <c>AVAL</c> table from each
/// generated script type name to a table from entity bits (canonical decimal) to that
/// script's value tree, written and read by the generated module of the assembly that
/// declares the script. Reads are lenient, so a field the reloaded assembly dropped or
/// retyped does not fail the reload. No reflection fallback is provided.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class ScriptSerializer
{
    private static readonly List<WeakReference<AcaciaScript>> TrackedInstances = new();
    private static readonly List<GeneratedBinding> GeneratedBindings = new();
    private static readonly Dictionary<string, GeneratedBinding> GeneratedBindingsByModule = new(
        StringComparer.Ordinal
    );
    private static readonly Dictionary<string, TypeOwnership> GeneratedTypeOwnership = new(StringComparer.Ordinal);

    public static void RegisterGeneratedModule(
        string moduleName,
        IReadOnlyList<string> ownedTypeNames,
        Func<AcaciaScript, Dictionary<string, object>> write,
        Action<AcaciaScript, Dictionary<string, object>, TreeLoadMode> read,
        Func<AcaciaScript, string?> typeName
    )
    {
        RuntimeReferenceGuards.RequireName(moduleName, nameof(moduleName));
        ArgumentNullException.ThrowIfNull(ownedTypeNames);
        ArgumentNullException.ThrowIfNull(write);
        ArgumentNullException.ThrowIfNull(read);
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
            if (string.Equals(normalizedTypeNames[i - 1], normalizedTypeNames[i], StringComparison.Ordinal))
            {
                throw new InvalidOperationException(
                    $"Generated script serializer module '{moduleName}' claims script type "
                        + $"'{normalizedTypeNames[i]}' more than once."
                );
            }
        }

        if (GeneratedBindingsByModule.TryGetValue(moduleName, out GeneratedBinding? existing))
        {
            if (existing.Matches(normalizedTypeNames, write, read, typeName))
                return;

            throw new InvalidOperationException(
                $"Generated script serializer module '{moduleName}' is already registered with a "
                    + "different binding contract."
            );
        }

        foreach (string ownedTypeName in normalizedTypeNames)
        {
            if (GeneratedTypeOwnership.TryGetValue(ownedTypeName, out TypeOwnership? owner))
            {
                throw new InvalidOperationException(
                    $"Generated script name '{ownedTypeName}' is already accepted by serializer "
                        + $"module '{owner.Binding.ModuleName}' and cannot also be accepted by '{moduleName}'."
                );
            }
        }
        var binding = new GeneratedBinding(moduleName, normalizedTypeNames, write, read, typeName);
        GeneratedBindings.Add(binding);
        GeneratedBindingsByModule.Add(moduleName, binding);
        foreach (string ownedTypeName in normalizedTypeNames)
            GeneratedTypeOwnership.Add(ownedTypeName, new TypeOwnership(binding, ownedTypeName));
    }

    /// <summary>Register an instance for reload tracking.</summary>
    public static void Track(AcaciaScript instance)
    {
        ArgumentNullException.ThrowIfNull(instance);
        foreach (WeakReference<AcaciaScript> weakReference in TrackedInstances)
        {
            if (weakReference.TryGetTarget(out AcaciaScript? tracked) && ReferenceEquals(tracked, instance))
                return;
        }
        TrackedInstances.Add(new WeakReference<AcaciaScript>(instance));
    }

    internal static void Untrack(AcaciaScript instance)
    {
        ArgumentNullException.ThrowIfNull(instance);
        TrackedInstances.RemoveAll(weakReference =>
            !weakReference.TryGetTarget(out AcaciaScript? tracked) || ReferenceEquals(tracked, instance)
        );
    }

    /// <summary>Prepare for reload by removing dead references.</summary>
    public static void PrepareForReload()
    {
        TrackedInstances.RemoveAll(wr => !wr.TryGetTarget(out _));
    }

    /// <summary>The snapshot of every live tracked script.</summary>
    public static byte[] SerializeAll()
    {
        var targets = new List<TrackedTarget>();
        foreach (WeakReference<AcaciaScript> weakReference in TrackedInstances.ToArray())
        {
            if (!weakReference.TryGetTarget(out AcaciaScript? instance))
                continue;
            EnsureGeneratedSerializerRegistered();
            GeneratedBinding binding = ResolveBinding(instance, out string typeName);
            targets.Add(new TrackedTarget(instance, binding, CreateTrackedInstanceKey(instance, typeName)));
        }

        var document = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach (TrackedTarget target in targets)
        {
            if (!document.TryGetValue(target.Key.CanonicalTypeName, out object? entities))
                document.Add(
                    target.Key.CanonicalTypeName,
                    entities = new Dictionary<string, object>(StringComparer.Ordinal)
                );
            var byEntity = (Dictionary<string, object>)entities;
            string entity = target.Key.EntityBits.ToString(CultureInfo.InvariantCulture);
            if (byEntity.ContainsKey(entity))
                throw new InvalidOperationException(
                    $"Tracked scripts contain an ambiguous reload key {FormatKey(target.Key)}."
                );
            byEntity.Add(entity, target.Binding.Write(target.Instance));
        }
        return BinaryValueWriter.EncodeTable(document);
    }

    /// <summary>
    /// Reads every script's value tree into the tracked script with the same type name and
    /// entity. Every snapshot record must have exactly one tracked target and every tracked
    /// script a record; when a read fails, the scripts already read get their state back.
    /// </summary>
    public static void DeserializeAll(ReadOnlySpan<byte> data)
    {
        if (data.Length == 0)
            return;

        Dictionary<string, object> document = DecodeSnapshot(data);
        if (document.Count == 0 && !HasLiveTrackedInstances())
            return;

        EnsureGeneratedSerializerRegistered();
        List<SnapshotRecord> records = ReadRecords(document);
        Dictionary<InstanceKey, TrackedTarget> targets = BuildTrackedTargetMap();
        var applications = new List<(SnapshotRecord Record, AcaciaScript Target)>(records.Count);
        var snapshotKeys = new HashSet<InstanceKey>();
        foreach (SnapshotRecord record in records)
        {
            if (!targets.TryGetValue(record.Key, out TrackedTarget? target))
                throw new InvalidDataException(
                    $"Script reload snapshot key {FormatKey(record.Key)} has no tracked target."
                );
            if (!ReferenceEquals(record.Binding, target.Binding))
            {
                throw new InvalidDataException(
                    $"Script reload snapshot key {FormatKey(record.Key)} resolves to a different serializer module."
                );
            }
            snapshotKeys.Add(record.Key);
            applications.Add((record, target.Instance));
        }

        foreach (InstanceKey targetKey in targets.Keys)
        {
            if (!snapshotKeys.Contains(targetKey))
            {
                throw new InvalidDataException(
                    $"Tracked reload target {FormatKey(targetKey)} is missing from the script reload snapshot."
                );
            }
        }

        var rollback = new List<Dictionary<string, object>>(applications.Count);
        foreach ((SnapshotRecord record, AcaciaScript target) in applications)
            rollback.Add(record.Binding.Write(target));

        try
        {
            foreach ((SnapshotRecord record, AcaciaScript target) in applications)
                record.Binding.Read(target, record.Fields, TreeLoadMode.Lenient);
        }
        catch (Exception applyError)
        {
            var rollbackErrors = new List<Exception>();
            for (int i = applications.Count - 1; i >= 0; i--)
            {
                (SnapshotRecord record, AcaciaScript target) = applications[i];
                try
                {
                    record.Binding.Read(target, rollback[i], TreeLoadMode.Lenient);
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
                    new AggregateException(rollbackErrors)
                );
            }
            throw;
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
    public static TAsset? LoadedAsset<TAsset>(object value)
        where TAsset : Asset =>
        Assets.TryGetLoaded(DataValueReader.ToAssetRef<TAsset>(value), out TAsset? asset) ? asset : null;

    internal static void ClearGeneratedBindings()
    {
        TrackedInstances.Clear();
        GeneratedBindings.Clear();
        GeneratedBindingsByModule.Clear();
        GeneratedTypeOwnership.Clear();
    }

    internal static bool TryGetGeneratedTypeName(AcaciaScript instance, out string? typeName)
    {
        ArgumentNullException.ThrowIfNull(instance);
        if (TryResolveBinding(instance, out _, out string? resolvedTypeName) && resolvedTypeName != null)
        {
            typeName = resolvedTypeName;
            return true;
        }

        typeName = null;
        return false;
    }

    private static Dictionary<string, object> DecodeSnapshot(ReadOnlySpan<byte> data)
    {
        try
        {
            return BinaryValueReader.DecodeTable(data);
        }
        catch (Exception error) when (error is FormatException or ArgumentException)
        {
            throw new InvalidDataException($"Script reload snapshot is not a value tree: {error.Message}", error);
        }
    }

    private static List<SnapshotRecord> ReadRecords(Dictionary<string, object> document)
    {
        var records = new List<SnapshotRecord>();
        foreach ((string typeName, object entities) in document)
        {
            if (!GeneratedTypeOwnership.TryGetValue(typeName, out TypeOwnership? ownership))
            {
                throw new InvalidDataException(
                    $"Script reload snapshot type '{typeName}' is not owned by a generated serializer module."
                );
            }
            if (entities is not Dictionary<string, object> byEntity)
                throw new InvalidDataException(
                    $"Script reload snapshot type '{typeName}' does not hold a table of entities."
                );
            foreach ((string entity, object fields) in byEntity)
            {
                var key = new InstanceKey(ownership.CanonicalTypeName, EntityBits(typeName, entity));
                if (fields is not Dictionary<string, object> table)
                    throw new InvalidDataException(
                        $"Script reload snapshot record {FormatKey(key)} is not a table of fields."
                    );
                records.Add(new SnapshotRecord(key, ownership.Binding, table));
            }
        }
        return records;
    }

    private static ulong EntityBits(string typeName, string entity)
    {
        ulong bits;
        try
        {
            bits = TreeReader.UInt64Key(entity);
        }
        catch (FormatException error)
        {
            throw new InvalidDataException(
                $"Script reload snapshot type '{typeName}' has an invalid entity key: {error.Message}",
                error
            );
        }
        if (bits == 0)
            throw new InvalidDataException("Script reload snapshot contains an empty entity identity.");
        return bits;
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
            if (!targets.TryAdd(key, new TrackedTarget(instance, binding, key)))
                throw new InvalidOperationException(
                    $"Tracked scripts contain an ambiguous reload key {FormatKey(key)}."
                );
        }

        return targets;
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

    private static InstanceKey CreateTrackedInstanceKey(AcaciaScript instance, string canonicalTypeName)
    {
        ulong entityBits = instance.Entity.Inner.Bits;
        if (entityBits == 0)
            throw new InvalidOperationException(
                $"Tracked script '{canonicalTypeName}' has no entity identity for reload."
            );
        return new InstanceKey(canonicalTypeName, entityBits);
    }

    private static string FormatKey(InstanceKey key) => $"('{key.CanonicalTypeName}', 0x{key.EntityBits:x16})";

    private static void EnsureGeneratedSerializerRegistered()
    {
        if (GeneratedBindings.Count == 0)
        {
            throw new InvalidOperationException(
                "Generated script serializer is not registered. Build the gameplay assembly with Acacia."
                    + "SourceGenerator and call GeneratedScriptSerializer.Register() before reload serialization."
            );
        }
    }

    private static GeneratedBinding ResolveBinding(AcaciaScript instance, out string typeName)
    {
        if (
            TryResolveBinding(instance, out GeneratedBinding? binding, out string? resolvedTypeName)
            && binding != null
            && resolvedTypeName != null
        )
        {
            typeName = resolvedTypeName;
            return binding;
        }

        throw new InvalidOperationException(
            $"Script type '{instance.GetType().FullName}' is missing from every generated serializer module."
        );
    }

    private static bool TryResolveBinding(AcaciaScript instance, out GeneratedBinding? binding, out string? typeName)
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
                    $"Script instance '{instance.GetType().FullName}' is claimed by serializer modules "
                        + $"'{binding.ModuleName}' as '{typeName}' and '{candidateBinding.ModuleName}' as "
                        + $"'{candidateTypeName}'."
                );
            }

            binding = candidateBinding;
            typeName = candidateTypeName;
        }

        return binding != null;
    }

    private static void ValidateBindingTypeName(GeneratedBinding binding, string typeName)
    {
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
        if (
            !GeneratedTypeOwnership.TryGetValue(typeName, out TypeOwnership? ownership)
            || !ReferenceEquals(ownership.Binding, binding)
            || !string.Equals(ownership.CanonicalTypeName, typeName, StringComparison.Ordinal)
        )
        {
            throw new InvalidOperationException(
                $"Generated serializer module '{binding.ModuleName}' reported unowned script type " + $"'{typeName}'."
            );
        }
    }

    private readonly record struct InstanceKey(string CanonicalTypeName, ulong EntityBits);

    private sealed class SnapshotRecord
    {
        internal SnapshotRecord(InstanceKey key, GeneratedBinding binding, Dictionary<string, object> fields)
        {
            Key = key;
            Binding = binding;
            Fields = fields;
        }

        internal InstanceKey Key { get; }
        internal GeneratedBinding Binding { get; }
        internal Dictionary<string, object> Fields { get; }
    }

    private sealed class TrackedTarget
    {
        internal TrackedTarget(AcaciaScript instance, GeneratedBinding binding, InstanceKey key)
        {
            Instance = instance;
            Binding = binding;
            Key = key;
        }

        internal AcaciaScript Instance { get; }
        internal GeneratedBinding Binding { get; }
        internal InstanceKey Key { get; }
    }

    private sealed class GeneratedBinding
    {
        internal GeneratedBinding(
            string moduleName,
            string[] ownedTypeNames,
            Func<AcaciaScript, Dictionary<string, object>> write,
            Action<AcaciaScript, Dictionary<string, object>, TreeLoadMode> read,
            Func<AcaciaScript, string?> typeName
        )
        {
            ModuleName = moduleName;
            OwnedTypeNames = ownedTypeNames;
            Write = write;
            Read = read;
            TypeName = typeName;
        }

        internal string ModuleName { get; }
        internal string[] OwnedTypeNames { get; }
        internal Func<AcaciaScript, Dictionary<string, object>> Write { get; }
        internal Action<AcaciaScript, Dictionary<string, object>, TreeLoadMode> Read { get; }
        internal Func<AcaciaScript, string?> TypeName { get; }

        internal bool Matches(
            IReadOnlyList<string> ownedTypeNames,
            Func<AcaciaScript, Dictionary<string, object>> write,
            Action<AcaciaScript, Dictionary<string, object>, TreeLoadMode> read,
            Func<AcaciaScript, string?> typeName
        )
        {
            return OwnedTypeNames.SequenceEqual(ownedTypeNames, StringComparer.Ordinal)
                && Write == write
                && Read == read
                && TypeName == typeName;
        }
    }

    private sealed class TypeOwnership
    {
        internal TypeOwnership(GeneratedBinding binding, string canonicalTypeName)
        {
            Binding = binding;
            CanonicalTypeName = canonicalTypeName;
        }

        internal GeneratedBinding Binding { get; }
        internal string CanonicalTypeName { get; }
    }
}
