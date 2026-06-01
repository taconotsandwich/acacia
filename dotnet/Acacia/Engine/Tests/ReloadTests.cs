using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

// W7: top-level partial AcaciaScript so the BehaviourRegistrationGenerator
// (which the test csproj now wires up as an Analyzer; see csproj for
// rationale) accepts it. Must be `partial` because a serialised field
// would otherwise trip ACACIA004.
internal partial class ManualScript : AcaciaScript
{
    public float Speed;
}

public class ReloadTests
{
    // Name string the test's hand-written serialiser registers as.
    // Decoupled from the actual reflection-resolved name; nothing else
    // in the test depends on it matching.
    private const string ManualScriptName = "Acacia.Engine.Tests.ReloadTests.ManualScript";

    [Fact]
    public void Serialize_Deserialize_Uses_Generated_Delegates()
    {
        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();

        var script = new ManualScript { Speed = 42.5f };
        var data = ScriptSerializer.SerializeAll();

        script.Speed = 0;
        ScriptSerializer.DeserializeAll(data);

        Assert.Equal(42.5f, script.Speed);

        ScriptSerializer.CompleteReload();
    }

    [Fact]
    public void Serialize_Requires_Generated_Registration()
    {
        ScriptSerializer.CompleteReload();
        ScriptSerializer.GeneratedSerialize = null;
        ScriptSerializer.GeneratedDeserialize = null;
        ScriptSerializer.GeneratedTypeName = null;

        var _ = new ManualScript();

        Assert.Throws<InvalidOperationException>(() => ScriptSerializer.SerializeAll());

        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();
    }

    [Fact]
    public void Serialize_Allows_Empty_Snapshot_Without_Generated_Registration()
    {
        ScriptSerializer.CompleteReload();
        ScriptSerializer.GeneratedSerialize = null;
        ScriptSerializer.GeneratedDeserialize = null;
        ScriptSerializer.GeneratedTypeName = null;

        var data = ScriptSerializer.SerializeAll();

        using var ms = new MemoryStream(data);
        using var reader = new BinaryReader(ms);
        Assert.Equal(0, reader.ReadInt32());

        ScriptSerializer.DeserializeAll(data);

        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();
    }

    [Fact]
    public void Deserialize_Allows_Empty_Snapshot_Without_Generated_Registration()
    {
        ScriptSerializer.CompleteReload();
        ScriptSerializer.GeneratedSerialize = null;
        ScriptSerializer.GeneratedDeserialize = null;
        ScriptSerializer.GeneratedTypeName = null;

        using var ms = new MemoryStream();
        using var writer = new BinaryWriter(ms);
        writer.Write(0);
        writer.Flush();

        ScriptSerializer.DeserializeAll(ms.ToArray());

        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();
    }

    [Fact]
    public void Deserialize_RejectsMalformedSnapshotShape()
    {
        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();

        using var negativeCountMs = new MemoryStream();
        using (var writer = new BinaryWriter(negativeCountMs, Encoding.UTF8, leaveOpen: true))
            writer.Write(-1);
        Assert.Throws<InvalidDataException>(() => ScriptSerializer.DeserializeAll(negativeCountMs.ToArray()));

        using var negativeFieldMs = new MemoryStream();
        using (var writer = new BinaryWriter(negativeFieldMs, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(1);
            writer.Write("Missing.Script");
            writer.Write(1);
            writer.Write("Speed");
            writer.Write(-1);
        }
        Assert.Throws<InvalidDataException>(() => ScriptSerializer.DeserializeAll(negativeFieldMs.ToArray()));

        using var trailingMs = new MemoryStream();
        using (var writer = new BinaryWriter(trailingMs, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(0);
            writer.Write((byte)1);
        }
        Assert.Throws<InvalidDataException>(() => ScriptSerializer.DeserializeAll(trailingMs.ToArray()));

        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();
    }

    [Fact]
    public void PrepareForReload_Cleans_Dead_References()
    {
        ScriptSerializer.CompleteReload();
        RegisterManualSerializer();

        CreateUnrootedScript();

        GC.Collect();
        GC.WaitForPendingFinalizers();

        ScriptSerializer.PrepareForReload();
        var data = ScriptSerializer.SerializeAll();
        using var ms = new MemoryStream(data);
        using var reader = new BinaryReader(ms);
        Assert.Equal(0, reader.ReadInt32());

        ScriptSerializer.CompleteReload();
    }

    private static void CreateUnrootedScript()
    {
        var _ = new ManualScript();
    }

    private static void RegisterManualSerializer()
    {
        ScriptSerializer.GeneratedTypeName = script =>
            script is ManualScript ? ManualScriptName : null;

        ScriptSerializer.GeneratedSerialize = (script, writer) =>
        {
            if (script is not ManualScript manual)
                throw new InvalidOperationException("Manual serializer only supports ManualScript.");

            writer.Write(ManualScriptName);
            writer.Write(1);
            writer.Write("Speed");

            using var fieldMs = new MemoryStream();
            using var fieldWriter = new BinaryWriter(fieldMs, Encoding.UTF8);
            fieldWriter.Write(manual.Speed);
            fieldWriter.Flush();

            var bytes = fieldMs.ToArray();
            writer.Write(bytes.Length);
            writer.Write(bytes);
        };

        ScriptSerializer.GeneratedDeserialize = (script, reader, fieldCount) =>
        {
            for (int i = 0; i < fieldCount; i++)
            {
                var fieldName = reader.ReadString();
                int len = reader.ReadInt32();
                var bytes = len > 0 ? reader.ReadBytes(len) : Array.Empty<byte>();

                if (script is ManualScript manual && fieldName == "Speed" && bytes.Length > 0)
                {
                    using var fieldMs = new MemoryStream(bytes);
                    using var fieldReader = new BinaryReader(fieldMs, Encoding.UTF8);
                    manual.Speed = fieldReader.ReadSingle();
                }
            }
        };
    }
}
