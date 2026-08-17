using System.ComponentModel;
using System.Text;

namespace Acacia.Engine.Serialization;

public static partial class ScriptSerializer
{
    private readonly record struct InstanceKey(
        string CanonicalTypeName,
        ulong EntityBits);

    private sealed class SerializationTarget
    {
        internal SerializationTarget(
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

    private sealed class SnapshotRecord
    {
        internal SnapshotRecord(
            InstanceKey key,
            GeneratedBinding binding,
            int fieldCount,
            byte[] fieldPayload)
        {
            Key = key;
            Binding = binding;
            FieldCount = fieldCount;
            FieldPayload = fieldPayload;
        }

        internal InstanceKey Key { get; }
        internal GeneratedBinding Binding { get; }
        internal int FieldCount { get; }
        internal byte[] FieldPayload { get; }
    }

    private sealed class TrackedTarget
    {
        internal TrackedTarget(
            AcaciaScript instance,
            GeneratedBinding binding)
        {
            Instance = instance;
            Binding = binding;
        }

        internal AcaciaScript Instance { get; }
        internal GeneratedBinding Binding { get; }
    }

    private sealed class GeneratedBinding
    {
        internal GeneratedBinding(
            string moduleName,
            string[] ownedTypeNames,
            Action<AcaciaScript, BinaryWriter> serializePayload,
            Action<AcaciaScript, BinaryReader, int> deserialize,
            Func<AcaciaScript, string?> typeName)
        {
            ModuleName = moduleName;
            OwnedTypeNames = ownedTypeNames;
            SerializePayload = serializePayload;
            Deserialize = deserialize;
            TypeName = typeName;
        }

        internal string ModuleName { get; }
        internal string[] OwnedTypeNames { get; }
        internal Action<AcaciaScript, BinaryWriter> SerializePayload { get; }
        internal Action<AcaciaScript, BinaryReader, int> Deserialize { get; }
        internal Func<AcaciaScript, string?> TypeName { get; }

        internal bool Matches(
            IReadOnlyList<string> ownedTypeNames,
            Action<AcaciaScript, BinaryWriter> serializePayload,
            Action<AcaciaScript, BinaryReader, int> deserialize,
            Func<AcaciaScript, string?> typeName)
        {
            return OwnedTypeNames.SequenceEqual(ownedTypeNames, StringComparer.Ordinal) &&
                SerializePayload == serializePayload &&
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
