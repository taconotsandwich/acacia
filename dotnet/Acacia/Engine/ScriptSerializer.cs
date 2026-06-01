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

    /// <summary>Source-generated per-instance serializer.</summary>
    public static Action<AcaciaScript, BinaryWriter>? GeneratedSerialize;

    /// <summary>Source-generated per-instance deserializer.</summary>
    public static Action<AcaciaScript, BinaryReader, int>? GeneratedDeserialize;

    /// <summary>Source-generated type name lookup for a live script instance.</summary>
    public static Func<AcaciaScript, string?>? GeneratedTypeName;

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
        using var writer = new BinaryWriter(ms, Encoding.UTF8);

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

            GeneratedSerialize!(instance, writer);
        }

        return ms.ToArray();
    }

    /// <summary>Deserialize and restore field values into tracked instances.</summary>
    public static void DeserializeAll(ReadOnlySpan<byte> data)
    {
        if (data.Length == 0)
            return;

        using var ms = new MemoryStream(data.ToArray());
        using var reader = new BinaryReader(ms, Encoding.UTF8);

        int count = reader.ReadInt32();
        if (count == 0)
            return;

        EnsureGeneratedSerializerRegistered();

        for (int i = 0; i < count; i++)
            DeserializeInstance(reader);
    }

    /// <summary>Complete the reload cycle by clearing tracked instances.</summary>
    public static void CompleteReload()
    {
        TrackedInstances.Clear();
    }

    private static void DeserializeInstance(BinaryReader reader)
    {
        var typeName = reader.ReadString();
        int fieldCount = reader.ReadInt32();

        AcaciaScript? target = null;
        foreach (var wr in TrackedInstances)
        {
            if (!wr.TryGetTarget(out var instance))
                continue;

            if (GeneratedTypeName!(instance) == typeName)
            {
                target = instance;
                break;
            }
        }

        if (target != null)
            GeneratedDeserialize!(target, reader, fieldCount);
        else
            SkipFields(reader, fieldCount);
    }

    private static void SkipFields(BinaryReader reader, int fieldCount)
    {
        for (int i = 0; i < fieldCount; i++)
        {
            reader.ReadString();
            int len = reader.ReadInt32();
            if (len > 0)
                reader.ReadBytes(len);
        }
    }

    private static void EnsureGeneratedSerializerRegistered()
    {
        if (GeneratedSerialize == null || GeneratedDeserialize == null || GeneratedTypeName == null)
        {
            throw new InvalidOperationException(
                "Generated script serializer is not registered. Build the gameplay assembly with Acacia.SourceGenerator and call GeneratedScriptSerializer.Register() before reload serialization.");
        }
    }
}
