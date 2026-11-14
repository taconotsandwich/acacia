namespace Acacia.Engine.Serialization;

public static partial class ScriptSerializer
{
    private readonly record struct InstanceKey(
        string CanonicalTypeName,
        ulong EntityBits);

    private sealed class SnapshotRecord
    {
        internal SnapshotRecord(
            InstanceKey key,
            GeneratedBinding binding,
            Dictionary<string, object> fields)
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
        internal TrackedTarget(
            AcaciaScript instance,
            GeneratedBinding binding,
            InstanceKey key)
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
            Func<AcaciaScript, string?> typeName)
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
            Func<AcaciaScript, string?> typeName)
        {
            return OwnedTypeNames.SequenceEqual(ownedTypeNames, StringComparer.Ordinal) &&
                Write == write &&
                Read == read &&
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
