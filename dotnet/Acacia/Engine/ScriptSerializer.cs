using System.ComponentModel;
using System.Text;

namespace Acacia.Engine;

/// <summary>
/// Generated script-state serializer used by reload and assembly swaps.
/// Runtime builds require source-generated metadata; no reflection fallback is provided.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class ScriptSerializer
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
        IReadOnlyDictionary<string, string> acceptedTypeAliases,
        Action<AcaciaScript, BinaryWriter> serialize,
        Action<AcaciaScript, BinaryReader, int> deserialize,
        Func<AcaciaScript, string?> typeName)
    {
        RuntimeReferenceGuards.RequireName(moduleName, nameof(moduleName));
        ArgumentNullException.ThrowIfNull(ownedTypeNames);
        ArgumentNullException.ThrowIfNull(acceptedTypeAliases);
        ArgumentNullException.ThrowIfNull(serialize);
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

        KeyValuePair<string, string>[] normalizedAliases = acceptedTypeAliases
            .OrderBy(pair => pair.Key, StringComparer.Ordinal)
            .ThenBy(pair => pair.Value, StringComparer.Ordinal)
            .ToArray();
        for (int i = 0; i < normalizedAliases.Length; i++)
        {
            KeyValuePair<string, string> alias = normalizedAliases[i];
            RuntimeReferenceGuards.RequireName(alias.Key, nameof(acceptedTypeAliases));
            RuntimeReferenceGuards.RequireName(alias.Value, nameof(acceptedTypeAliases));
            if (Array.BinarySearch(
                    normalizedTypeNames,
                    alias.Value,
                    StringComparer.Ordinal) < 0)
            {
                throw new InvalidOperationException(
                    $"Generated script serializer module '{moduleName}' maps alias '{alias.Key}' " +
                    $"to unowned canonical type '{alias.Value}'.");
            }
            if (Array.BinarySearch(
                    normalizedTypeNames,
                    alias.Key,
                    StringComparer.Ordinal) >= 0)
            {
                throw new InvalidOperationException(
                    $"Generated script serializer module '{moduleName}' claims '{alias.Key}' as both " +
                    "a canonical type and a renamed alias.");
            }
            if (i > 0 && string.Equals(
                    normalizedAliases[i - 1].Key,
                    alias.Key,
                    StringComparison.Ordinal))
            {
                throw new InvalidOperationException(
                    $"Generated script serializer module '{moduleName}' maps alias '{alias.Key}' " +
                    "more than once.");
            }
        }

        if (GeneratedBindingsByModule.TryGetValue(moduleName, out GeneratedBinding? existing))
        {
            if (existing.Matches(
                    normalizedTypeNames,
                    normalizedAliases,
                    serialize,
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
        foreach (KeyValuePair<string, string> alias in normalizedAliases)
        {
            if (GeneratedTypeOwnership.TryGetValue(alias.Key, out TypeOwnership? owner))
            {
                throw new InvalidOperationException(
                    $"Generated script name '{alias.Key}' is already accepted by serializer module " +
                    $"'{owner.Binding.ModuleName}' and cannot also be accepted by '{moduleName}'.");
            }
        }

        var binding = new GeneratedBinding(
            moduleName,
            normalizedTypeNames,
            normalizedAliases,
            serialize,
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
        foreach (KeyValuePair<string, string> alias in normalizedAliases)
        {
            GeneratedTypeOwnership.Add(
                alias.Key,
                new TypeOwnership(binding, alias.Value));
        }
    }

    /// <summary>Register an instance for reload tracking.</summary>
    public static void Track(AcaciaScript instance)
    {
        TrackedInstances.Add(new WeakReference<AcaciaScript>(instance));
    }

    /// <summary>Prepare for reload by removing dead references.</summary>
    public static void PrepareForReload()
    {
        TrackedInstances.RemoveAll(wr => !wr.TryGetTarget(out _));
    }

    /// <summary>Serialize all tracked instances to a byte array.</summary>
    public static byte[] SerializeAll()
    {
        using var ms = new MemoryStream();
        using var writer = new BinaryWriter(ms, RuntimeReferenceGuards.StrictUtf8);

        var snapshot = TrackedInstances.ToArray();

        int liveCount = 0;
        foreach (var wr in snapshot)
        {
            if (wr.TryGetTarget(out _))
                liveCount++;
        }

        writer.Write(liveCount);
        if (liveCount == 0)
            return ms.ToArray();

        EnsureGeneratedSerializerRegistered();

        foreach (var wr in snapshot)
        {
            if (!wr.TryGetTarget(out var instance))
                continue;

            GeneratedBinding binding = ResolveBinding(instance, out _);
            binding.Serialize(instance, writer);
        }

        return ms.ToArray();
    }

    /// <summary>Deserialize and restore field values into tracked instances.</summary>
    public static void DeserializeAll(ReadOnlySpan<byte> data)
    {
        if (data.Length == 0)
            return;

        using var ms = new MemoryStream(data.ToArray());
        using var reader = new BinaryReader(ms, RuntimeReferenceGuards.StrictUtf8);

        int count = reader.ReadInt32();
        if (count < 0)
            throw new InvalidDataException("Script reload snapshot has a negative instance count.");
        if (count == 0)
        {
            if (ms.Position != ms.Length)
                throw new InvalidDataException("Script reload snapshot contains trailing bytes.");
            return;
        }

        EnsureGeneratedSerializerRegistered();

        for (int i = 0; i < count; i++)
            DeserializeInstance(reader);

        if (ms.Position != ms.Length)
            throw new InvalidDataException("Script reload snapshot contains trailing bytes.");
    }

    /// <summary>Complete the reload cycle by clearing tracked instances.</summary>
    public static void CompleteReload()
    {
        TrackedInstances.Clear();
    }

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

    private static void DeserializeInstance(BinaryReader reader)
    {
        var typeName = reader.ReadString();
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
        int fieldCount = reader.ReadInt32();
        if (fieldCount < 0)
            throw new InvalidDataException($"Script reload snapshot for '{typeName}' has a negative field count.");

        if (!GeneratedTypeOwnership.TryGetValue(typeName, out TypeOwnership? ownership))
        {
            SkipFields(reader, fieldCount);
            return;
        }
        GeneratedBinding binding = ownership.Binding;

        AcaciaScript? target = null;
        foreach (var wr in TrackedInstances)
        {
            if (!wr.TryGetTarget(out var instance))
                continue;

            string? candidate = binding.TypeName(instance);
            if (candidate == null)
                continue;
            ValidateBindingTypeName(binding, candidate);
            if (string.Equals(
                    candidate,
                    ownership.CanonicalTypeName,
                    StringComparison.Ordinal))
            {
                target = instance;
                break;
            }
        }

        if (target != null)
            binding.Deserialize(target, reader, fieldCount);
        else
            SkipFields(reader, fieldCount);
    }

    private static void SkipFields(BinaryReader reader, int fieldCount)
    {
        for (int i = 0; i < fieldCount; i++)
        {
            var fieldName = reader.ReadString();
            RuntimeReferenceGuards.RequireName(fieldName, nameof(fieldName));
            int len = reader.ReadInt32();
            if (len < 0)
                throw new InvalidDataException($"Script reload field '{fieldName}' has a negative payload length.");
            if (len == 0)
                continue;

            byte[] bytes = reader.ReadBytes(len);
            if (bytes.Length != len)
                throw new InvalidDataException($"Script reload field '{fieldName}' ended before its payload was complete.");
        }
    }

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

    private sealed class GeneratedBinding
    {
        internal GeneratedBinding(
            string moduleName,
            string[] ownedTypeNames,
            KeyValuePair<string, string>[] acceptedTypeAliases,
            Action<AcaciaScript, BinaryWriter> serialize,
            Action<AcaciaScript, BinaryReader, int> deserialize,
            Func<AcaciaScript, string?> typeName)
        {
            ModuleName = moduleName;
            OwnedTypeNames = ownedTypeNames;
            AcceptedTypeAliases = acceptedTypeAliases;
            Serialize = serialize;
            Deserialize = deserialize;
            TypeName = typeName;
        }

        internal string ModuleName { get; }
        internal string[] OwnedTypeNames { get; }
        internal KeyValuePair<string, string>[] AcceptedTypeAliases { get; }
        internal Action<AcaciaScript, BinaryWriter> Serialize { get; }
        internal Action<AcaciaScript, BinaryReader, int> Deserialize { get; }
        internal Func<AcaciaScript, string?> TypeName { get; }

        internal bool Matches(
            IReadOnlyList<string> ownedTypeNames,
            IReadOnlyList<KeyValuePair<string, string>> acceptedTypeAliases,
            Action<AcaciaScript, BinaryWriter> serialize,
            Action<AcaciaScript, BinaryReader, int> deserialize,
            Func<AcaciaScript, string?> typeName)
        {
            return OwnedTypeNames.SequenceEqual(ownedTypeNames, StringComparer.Ordinal) &&
                AcceptedTypeAliases.SequenceEqual(acceptedTypeAliases) &&
                Serialize == serialize &&
                Deserialize == deserialize &&
                TypeName == typeName;
        }
    }

    private sealed class TypeOwnership
    {
        internal TypeOwnership(
            GeneratedBinding binding,
            string canonicalTypeName)
        {
            Binding = binding;
            CanonicalTypeName = canonicalTypeName;
        }

        internal GeneratedBinding Binding { get; }
        internal string CanonicalTypeName { get; }
    }
}
