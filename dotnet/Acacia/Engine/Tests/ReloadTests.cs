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

internal partial class PackageManualScript : AcaciaScript
{
}

public class ReloadTests
{
    // Name string the test's hand-written serialiser registers as.
    // Decoupled from the actual reflection-resolved name; nothing else
    // in the test depends on it matching.
    private const string ManualScriptName = "Acacia.Engine.Tests.ReloadTests.ManualScript";
    private const string LegacyManualScriptName = "Acacia.Engine.Tests.ReloadTests.LegacyManualScript";
    private const string PackageScriptName = "Acacia.Engine.Tests.ReloadTests.PackageManualScript";

    [Fact]
    public void Serialize_Deserialize_Uses_Generated_Delegates()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();

        var script = new ManualScript { Speed = 42.5f };
        var data = ScriptSerializer.SerializeAll();

        script.Speed = 0;
        ScriptSerializer.DeserializeAll(data);

        Assert.Equal(42.5f, script.Speed);

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Serialize_Requires_Generated_Registration()
    {
        ScriptSerializer.ClearGeneratedBindings();

        var _ = new ManualScript();

        Assert.Throws<InvalidOperationException>(() => ScriptSerializer.SerializeAll());

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Serialize_Allows_Empty_Snapshot_Without_Generated_Registration()
    {
        ScriptSerializer.ClearGeneratedBindings();

        var data = ScriptSerializer.SerializeAll();

        using var ms = new MemoryStream(data);
        using var reader = new BinaryReader(ms);
        Assert.Equal(0, reader.ReadInt32());

        ScriptSerializer.DeserializeAll(data);

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Allows_Empty_Snapshot_Without_Generated_Registration()
    {
        ScriptSerializer.ClearGeneratedBindings();

        using var ms = new MemoryStream();
        using var writer = new BinaryWriter(ms);
        writer.Write(0);
        writer.Flush();

        ScriptSerializer.DeserializeAll(ms.ToArray());

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_RejectsMalformedSnapshotShape()
    {
        ScriptSerializer.ClearGeneratedBindings();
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

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void PrepareForReload_Cleans_Dead_References()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();

        CreateUnrootedScript();

        GC.Collect();
        GC.WaitForPendingFinalizers();

        ScriptSerializer.PrepareForReload();
        var data = ScriptSerializer.SerializeAll();
        using var ms = new MemoryStream(data);
        using var reader = new BinaryReader(ms);
        Assert.Equal(0, reader.ReadInt32());

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Entry_And_Package_Serializer_Modules_Compose_For_RoundTrip()
    {
        ScriptSerializer.ClearGeneratedBindings();
        int entrySerializeCount = 0;
        int packageSerializeCount = 0;
        int entryDeserializeCount = 0;
        int packageDeserializeCount = 0;

        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (script, writer) =>
            {
                Assert.IsType<ManualScript>(script);
                entrySerializeCount++;
                WriteEmptyRecord(writer, ManualScriptName);
            },
            (script, _, fieldCount) =>
            {
                Assert.IsType<ManualScript>(script);
                Assert.Equal(0, fieldCount);
                entryDeserializeCount++;
            },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Package",
            new[] { PackageScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (script, writer) =>
            {
                Assert.IsType<PackageManualScript>(script);
                packageSerializeCount++;
                WriteEmptyRecord(writer, PackageScriptName);
            },
            (script, _, fieldCount) =>
            {
                Assert.IsType<PackageManualScript>(script);
                Assert.Equal(0, fieldCount);
                packageDeserializeCount++;
            },
            script => script.GetType() == typeof(PackageManualScript) ? PackageScriptName : null);

        var entry = new ManualScript();
        var package = new PackageManualScript();

        byte[] data = ScriptSerializer.SerializeAll();
        Assert.Equal(1, entrySerializeCount);
        Assert.Equal(1, packageSerializeCount);

        ScriptSerializer.DeserializeAll(data);
        Assert.Equal(1, entryDeserializeCount);
        Assert.Equal(1, packageDeserializeCount);
        GC.KeepAlive(entry);
        GC.KeepAlive(package);

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Generated_Module_Registration_Is_Idempotent_Only_For_Exact_Binding()
    {
        ScriptSerializer.ClearGeneratedBindings();
        Action<AcaciaScript, BinaryWriter> serialize = (_, writer) =>
            WriteEmptyRecord(writer, ManualScriptName);
        Action<AcaciaScript, BinaryReader, int> deserialize = (_, _, _) => { };
        Func<AcaciaScript, string?> typeName = script =>
            script.GetType() == typeof(ManualScript) ? ManualScriptName : null;

        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            serialize,
            deserialize,
            typeName);
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            serialize,
            deserialize,
            typeName);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Entry",
                new[] { ManualScriptName },
                new Dictionary<string, string>(StringComparer.Ordinal),
                (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
                deserialize,
                typeName));
        Assert.Contains("different binding contract", error.Message, StringComparison.Ordinal);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Generated_Module_Registration_Rejects_Duplicate_Type_Ownership()
    {
        ScriptSerializer.ClearGeneratedBindings();
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Package",
                new[] { ManualScriptName },
                new Dictionary<string, string>(StringComparer.Ordinal),
                (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
                (_, _, _) => { },
                script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null));
        Assert.Equal(
            $"Generated script name '{ManualScriptName}' is already accepted by serializer module " +
            "'ReloadTests.Entry' and cannot also be accepted by 'ReloadTests.Package'.",
            error.Message);

        ScriptSerializer.ClearGeneratedBindings();
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal)
            {
                [LegacyManualScriptName] = ManualScriptName,
            },
            (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        InvalidOperationException aliasError = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Package",
                new[] { LegacyManualScriptName },
                new Dictionary<string, string>(StringComparer.Ordinal),
                (_, writer) => WriteEmptyRecord(writer, LegacyManualScriptName),
                (_, _, _) => { },
                _ => null));
        Assert.Equal(
            $"Generated script name '{LegacyManualScriptName}' is already accepted by serializer " +
            "module 'ReloadTests.Entry' and cannot also be accepted by 'ReloadTests.Package'.",
            aliasError.Message);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Maps_RenamedFrom_Alias_To_Current_Canonical_Type()
    {
        ScriptSerializer.ClearGeneratedBindings();
        int deserializeCount = 0;
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal)
            {
                [LegacyManualScriptName] = ManualScriptName,
            },
            (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
            (script, _, fieldCount) =>
            {
                Assert.IsType<ManualScript>(script);
                Assert.Equal(0, fieldCount);
                deserializeCount++;
            },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        var current = new ManualScript();
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(1);
            WriteEmptyRecord(writer, LegacyManualScriptName);
        }

        ScriptSerializer.DeserializeAll(stream.ToArray());

        Assert.Equal(1, deserializeCount);
        GC.KeepAlive(current);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Serialize_Rejects_Unowned_Or_Multiply_Claimed_Runtime_Type()
    {
        ScriptSerializer.ClearGeneratedBindings();
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
            (_, _, _) => { },
            _ => PackageScriptName);
        var unowned = new ManualScript();
        InvalidOperationException unownedError = Assert.Throws<InvalidOperationException>(
            () => ScriptSerializer.SerializeAll());
        Assert.Contains("reported unowned script type", unownedError.Message, StringComparison.Ordinal);
        GC.KeepAlive(unowned);

        ScriptSerializer.ClearGeneratedBindings();
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (_, writer) => WriteEmptyRecord(writer, ManualScriptName),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Package",
            new[] { PackageScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (_, writer) => WriteEmptyRecord(writer, PackageScriptName),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? PackageScriptName : null);
        var multiplyClaimed = new ManualScript();
        InvalidOperationException claimError = Assert.Throws<InvalidOperationException>(
            () => ScriptSerializer.SerializeAll());
        Assert.Contains("claimed by serializer modules", claimError.Message, StringComparison.Ordinal);
        GC.KeepAlive(multiplyClaimed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    private static void CreateUnrootedScript()
    {
        var _ = new ManualScript();
    }

    private static void WriteEmptyRecord(BinaryWriter writer, string typeName)
    {
        writer.Write(typeName);
        writer.Write(0);
    }

    private static void RegisterManualSerializer()
    {
        Func<AcaciaScript, string?> typeName = script =>
            script is ManualScript ? ManualScriptName : null;

        Action<AcaciaScript, BinaryWriter> serialize = (script, writer) =>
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

        Action<AcaciaScript, BinaryReader, int> deserialize = (script, reader, fieldCount) =>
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

        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            serialize,
            deserialize,
            typeName);
    }
}
