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
    private const ulong FirstEntityBits = 0x0000_0001_0000_1001;
    private const ulong SecondEntityBits = 0x0000_0001_0000_1002;

    [Fact]
    public void Serialize_Deserialize_Uses_Generated_Delegates()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();

        var script = Bind(new ManualScript { Speed = 42.5f }, FirstEntityBits);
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
    public void Serialize_Ignores_Retained_Unbound_Instance()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();

        var script = Bind(new ManualScript { Speed = 42.5f }, FirstEntityBits);
        script.UnbindAttachment();

        byte[] data = ScriptSerializer.SerializeAll();
        using var stream = new MemoryStream(data);
        using var reader = new BinaryReader(stream);
        Assert.Equal(0, reader.ReadInt32());
        GC.KeepAlive(script);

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
            writer.Write(FirstEntityBits);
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
                WriteEmptyPayload(writer);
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
                WriteEmptyPayload(writer);
            },
            (script, _, fieldCount) =>
            {
                Assert.IsType<PackageManualScript>(script);
                Assert.Equal(0, fieldCount);
                packageDeserializeCount++;
            },
            script => script.GetType() == typeof(PackageManualScript) ? PackageScriptName : null);

        var entry = Bind(new ManualScript(), FirstEntityBits);
        var package = Bind(new PackageManualScript(), SecondEntityBits);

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
            WriteEmptyPayload(writer);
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
                (_, writer) => WriteEmptyPayload(writer),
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
            (_, writer) => WriteEmptyPayload(writer),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Package",
                new[] { ManualScriptName },
                new Dictionary<string, string>(StringComparer.Ordinal),
                (_, writer) => WriteEmptyPayload(writer),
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
            (_, writer) => WriteEmptyPayload(writer),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        InvalidOperationException aliasError = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Package",
                new[] { LegacyManualScriptName },
                new Dictionary<string, string>(StringComparer.Ordinal),
                (_, writer) => WriteEmptyPayload(writer),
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
            (_, writer) => WriteEmptyPayload(writer),
            (script, _, fieldCount) =>
            {
                Assert.IsType<ManualScript>(script);
                Assert.Equal(0, fieldCount);
                deserializeCount++;
            },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        var current = Bind(new ManualScript(), FirstEntityBits);
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(1);
            writer.Write(FirstEntityBits);
            writer.Write(LegacyManualScriptName);
            WriteEmptyPayload(writer);
        }

        ScriptSerializer.DeserializeAll(stream.ToArray());

        Assert.Equal(1, deserializeCount);
        GC.KeepAlive(current);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Uses_Type_And_Entity_Key_For_Same_Type_Instances()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();

        var originalFirst = Bind(
            new ManualScript { Speed = 12.5f },
            FirstEntityBits);
        var originalSecond = Bind(
            new ManualScript { Speed = 87.25f },
            SecondEntityBits);
        byte[] snapshot = ScriptSerializer.SerializeAll();

        ScriptSerializer.CompleteReload();
        var restoredSecond = Bind(new ManualScript(), SecondEntityBits);
        var restoredFirst = Bind(new ManualScript(), FirstEntityBits);

        ScriptSerializer.DeserializeAll(snapshot);

        Assert.Equal(12.5f, restoredFirst.Speed);
        Assert.Equal(87.25f, restoredSecond.Speed);
        GC.KeepAlive(originalFirst);
        GC.KeepAlive(originalSecond);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Rejects_Duplicate_Keys_Before_Applying_Fields()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var target = Bind(
            new ManualScript { Speed = 99f },
            FirstEntityBits);

        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(2);
            WriteManualSnapshotRecord(writer, FirstEntityBits, 1f);
            WriteManualSnapshotRecord(writer, FirstEntityBits, 2f);
        }

        InvalidDataException error = Assert.Throws<InvalidDataException>(
            () => ScriptSerializer.DeserializeAll(stream.ToArray()));

        Assert.Contains("duplicate key", error.Message, StringComparison.Ordinal);
        Assert.Equal(99f, target.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Rejects_Missing_Keys_Before_Applying_Fields()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var first = Bind(
            new ManualScript { Speed = 99f },
            FirstEntityBits);
        var second = Bind(
            new ManualScript { Speed = 88f },
            SecondEntityBits);

        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(1);
            WriteManualSnapshotRecord(writer, FirstEntityBits, 1f);
        }

        InvalidDataException error = Assert.Throws<InvalidDataException>(
            () => ScriptSerializer.DeserializeAll(stream.ToArray()));

        Assert.Contains("missing from", error.Message, StringComparison.Ordinal);
        Assert.Equal(99f, first.Speed);
        Assert.Equal(88f, second.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Serialize_Rejects_Ambiguous_Tracked_Keys()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var first = Bind(new ManualScript(), FirstEntityBits);
        var second = Bind(new ManualScript(), FirstEntityBits);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(
            () => ScriptSerializer.SerializeAll());

        Assert.Contains("ambiguous reload key", error.Message, StringComparison.Ordinal);
        GC.KeepAlive(first);
        GC.KeepAlive(second);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Rejects_Ambiguous_Tracked_Keys_Before_Applying_Fields()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var first = Bind(
            new ManualScript { Speed = 99f },
            FirstEntityBits);
        var second = Bind(
            new ManualScript { Speed = 88f },
            FirstEntityBits);

        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(1);
            WriteManualSnapshotRecord(writer, FirstEntityBits, 1f);
        }

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(
            () => ScriptSerializer.DeserializeAll(stream.ToArray()));

        Assert.Contains("ambiguous reload key", error.Message, StringComparison.Ordinal);
        Assert.Equal(99f, first.Speed);
        Assert.Equal(88f, second.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Rolls_Back_All_Targets_When_A_Later_Apply_Fails()
    {
        ScriptSerializer.ClearGeneratedBindings();
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (script, writer) =>
            {
                var manual = Assert.IsType<ManualScript>(script);
                WriteManualPayload(writer, manual.Speed);
            },
            (script, reader, fieldCount) =>
            {
                var manual = Assert.IsType<ManualScript>(script);
                for (int i = 0; i < fieldCount; i++)
                {
                    string fieldName = reader.ReadString();
                    int length = reader.ReadInt32();
                    byte[] bytes = reader.ReadBytes(length);
                    if (fieldName != "Speed")
                        continue;

                    using var fieldStream = new MemoryStream(bytes, writable: false);
                    using var fieldReader = new BinaryReader(fieldStream, Encoding.UTF8);
                    manual.Speed = fieldReader.ReadSingle();
                    if (manual.Speed == 2f)
                        throw new InvalidOperationException("second payload failed");
                }
            },
            script => script is ManualScript ? ManualScriptName : null);
        var first = Bind(new ManualScript { Speed = 10f }, FirstEntityBits);
        var second = Bind(new ManualScript { Speed = 20f }, SecondEntityBits);

        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true))
        {
            writer.Write(2);
            WriteManualSnapshotRecord(writer, FirstEntityBits, 1f);
            WriteManualSnapshotRecord(writer, SecondEntityBits, 2f);
        }

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(
            () => ScriptSerializer.DeserializeAll(stream.ToArray()));

        Assert.Equal("second payload failed", error.Message);
        Assert.Equal(10f, first.Speed);
        Assert.Equal(20f, second.Speed);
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
            (_, writer) => WriteEmptyPayload(writer),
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
            (_, writer) => WriteEmptyPayload(writer),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null);
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Package",
            new[] { PackageScriptName },
            new Dictionary<string, string>(StringComparer.Ordinal),
            (_, writer) => WriteEmptyPayload(writer),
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

    private static void WriteEmptyPayload(BinaryWriter writer)
    {
        writer.Write(0);
    }

    private static void WriteManualSnapshotRecord(
        BinaryWriter writer,
        ulong entityBits,
        float speed)
    {
        writer.Write(entityBits);
        writer.Write(ManualScriptName);
        WriteManualPayload(writer, speed);
    }

    private static void WriteManualPayload(BinaryWriter writer, float speed)
    {
        writer.Write(1);
        writer.Write("Speed");

        using var fieldMs = new MemoryStream();
        using var fieldWriter = new BinaryWriter(fieldMs, Encoding.UTF8);
        fieldWriter.Write(speed);
        fieldWriter.Flush();

        byte[] bytes = fieldMs.ToArray();
        writer.Write(bytes.Length);
        writer.Write(bytes);
    }

    private static T Bind<T>(T script, ulong entityBits) where T : AcaciaScript
    {
        script.Entity = new EntityRef(new Entity { Bits = entityBits });
        return script;
    }

    private static void RegisterManualSerializer()
    {
        Func<AcaciaScript, string?> typeName = script =>
            script is ManualScript ? ManualScriptName : null;

        Action<AcaciaScript, BinaryWriter> serialize = (script, writer) =>
        {
            if (script is not ManualScript manual)
                throw new InvalidOperationException("Manual serializer only supports ManualScript.");

            WriteManualPayload(writer, manual.Speed);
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
