using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptReloadCollection.Name)]
public class ReloadTests
{
    // Name string the test's hand-written serialiser registers as.
    // Decoupled from the actual reflection-resolved name; nothing else
    // in the test depends on it matching.
    private const string ManualScriptName = "Acacia.Engine.Tests.ReloadTests.ManualScript";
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

        Assert.Empty(BinaryValueReader.DecodeTable(data));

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
        Assert.Empty(BinaryValueReader.DecodeTable(data));
        GC.KeepAlive(script);

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Allows_Empty_Snapshot_Without_Generated_Registration()
    {
        ScriptSerializer.ClearGeneratedBindings();

        ScriptSerializer.DeserializeAll(BinaryValueWriter.EncodeTable(new Dictionary<string, object>()));

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Theory]
    [InlineData("not a value tree")]
    [InlineData("does not hold a table of entities")]
    [InlineData("has an invalid entity key")]
    [InlineData("contains an empty entity identity")]
    [InlineData("is not a table of fields")]
    [InlineData("is not owned by a generated serializer module")]
    public void Deserialize_RejectsMalformedSnapshotShape(string problem)
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var script = Bind(new ManualScript { Speed = 99f }, FirstEntityBits);

        InvalidDataException error = Assert.Throws<InvalidDataException>(() =>
            ScriptSerializer.DeserializeAll(MalformedSnapshot(problem))
        );

        Assert.Contains(problem, error.Message, StringComparison.Ordinal);
        Assert.Equal(99f, script.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_PassesOverATypeNoModuleOwns()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var script = Bind(new ManualScript { Speed = 99f }, FirstEntityBits);
        string entity = FirstEntityBits.ToString(System.Globalization.CultureInfo.InvariantCulture);

        ScriptSerializer.DeserializeAll(
            BinaryValueWriter.EncodeTable(
                new Dictionary<string, object>
                {
                    ["Removed.Script"] = Entities(entity, new Dictionary<string, object>()),
                    [ManualScriptName] = Entities(entity, new Dictionary<string, object> { ["Speed"] = 42.5 }),
                }
            )
        );

        Assert.Equal(42.5f, script.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_PassesOverTheLastScriptAGameHad()
    {
        ScriptSerializer.ClearGeneratedBindings();

        ScriptSerializer.DeserializeAll(
            BinaryValueWriter.EncodeTable(
                new Dictionary<string, object> { ["Removed.Script"] = Entities("7", new Dictionary<string, object>()) }
            )
        );
    }

    [Fact]
    public void Deserialize_RefusesAMalformedRecordOfATypeNoModuleOwns()
    {
        ScriptSerializer.ClearGeneratedBindings();
        byte[] snapshot = BinaryValueWriter.EncodeTable(
            new Dictionary<string, object> { ["Removed.Script"] = Entities("01", new Dictionary<string, object>()) }
        );

        InvalidDataException error = Assert.Throws<InvalidDataException>(() =>
            ScriptSerializer.DeserializeAll(snapshot)
        );

        Assert.Contains("has an invalid entity key", error.Message, StringComparison.Ordinal);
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
        Assert.Empty(BinaryValueReader.DecodeTable(data));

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
            script =>
            {
                Assert.IsType<ManualScript>(script);
                entrySerializeCount++;
                return new Dictionary<string, object>();
            },
            (script, table, mode) =>
            {
                Assert.IsType<ManualScript>(script);
                Assert.Empty(table);
                Assert.Equal(TreeLoadMode.Lenient, mode);
                entryDeserializeCount++;
            },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null
        );
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Package",
            new[] { PackageScriptName },
            script =>
            {
                Assert.IsType<PackageManualScript>(script);
                packageSerializeCount++;
                return new Dictionary<string, object>();
            },
            (script, table, _) =>
            {
                Assert.IsType<PackageManualScript>(script);
                Assert.Empty(table);
                packageDeserializeCount++;
            },
            script => script.GetType() == typeof(PackageManualScript) ? PackageScriptName : null
        );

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
        Func<AcaciaScript, Dictionary<string, object>> write = _ => new Dictionary<string, object>();
        Action<AcaciaScript, Dictionary<string, object>, TreeLoadMode> read = (_, _, _) => { };
        Func<AcaciaScript, string?> typeName = script =>
            script.GetType() == typeof(ManualScript) ? ManualScriptName : null;

        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            write,
            read,
            typeName
        );
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            write,
            read,
            typeName
        );

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Entry",
                new[] { ManualScriptName },
                _ => new Dictionary<string, object>(),
                read,
                typeName
            )
        );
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
            _ => new Dictionary<string, object>(),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null
        );

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.RegisterGeneratedModule(
                "ReloadTests.Package",
                new[] { ManualScriptName },
                _ => new Dictionary<string, object>(),
                (_, _, _) => { },
                script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null
            )
        );
        Assert.Equal(
            $"Generated script name '{ManualScriptName}' is already accepted by serializer module "
                + "'ReloadTests.Entry' and cannot also be accepted by 'ReloadTests.Package'.",
            error.Message
        );

        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Uses_Type_And_Entity_Key_For_Same_Type_Instances()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();

        var originalFirst = Bind(new ManualScript { Speed = 12.5f }, FirstEntityBits);
        var originalSecond = Bind(new ManualScript { Speed = 87.25f }, SecondEntityBits);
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
        var target = Bind(new ManualScript { Speed = 99f }, FirstEntityBits);

        // The value tree keeps one value per key, so the duplicate is patched into the bytes.
        byte[] snapshot = Snapshot((FirstEntityBits, 1f), (SecondEntityBits, 2f));
        byte[] second = Encoding.UTF8.GetBytes(
            SecondEntityBits.ToString(System.Globalization.CultureInfo.InvariantCulture)
        );
        byte[] first = Encoding.UTF8.GetBytes(
            FirstEntityBits.ToString(System.Globalization.CultureInfo.InvariantCulture)
        );
        int at = snapshot.AsSpan().IndexOf(second);
        Assert.True(at >= 0);
        first.CopyTo(snapshot, at);

        InvalidDataException error = Assert.Throws<InvalidDataException>(() =>
            ScriptSerializer.DeserializeAll(snapshot)
        );

        Assert.Contains("duplicate", error.Message, StringComparison.Ordinal);
        Assert.Equal(99f, target.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Leaves_A_Script_Without_A_Record_As_It_Was_Attached()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var first = Bind(new ManualScript { Speed = 99f }, FirstEntityBits);
        var second = Bind(new ManualScript { Speed = 88f }, SecondEntityBits);

        ScriptSerializer.DeserializeAll(Snapshot((FirstEntityBits, 1f)));

        Assert.Equal(1f, first.Speed);
        Assert.Equal(88f, second.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Deserialize_Passes_Over_The_Record_Of_A_Script_That_Waits()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var first = Bind(new ManualScript { Speed = 99f }, FirstEntityBits);

        ScriptSerializer.DeserializeAll(Snapshot((SecondEntityBits, 2f), (FirstEntityBits, 1f)));

        Assert.Equal(1f, first.Speed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    [Fact]
    public void Serialize_Rejects_Ambiguous_Tracked_Keys()
    {
        ScriptSerializer.ClearGeneratedBindings();
        RegisterManualSerializer();
        var first = Bind(new ManualScript(), FirstEntityBits);
        var second = Bind(new ManualScript(), FirstEntityBits);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.SerializeAll()
        );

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
        var first = Bind(new ManualScript { Speed = 99f }, FirstEntityBits);
        var second = Bind(new ManualScript { Speed = 88f }, FirstEntityBits);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.DeserializeAll(Snapshot((FirstEntityBits, 1f)))
        );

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
            WriteManual,
            (script, table, _) =>
            {
                var manual = Assert.IsType<ManualScript>(script);
                ReadManual(manual, table);
                if (manual.Speed == 2f)
                    throw new InvalidOperationException("second payload failed");
            },
            script => script is ManualScript ? ManualScriptName : null
        );
        var first = Bind(new ManualScript { Speed = 10f }, FirstEntityBits);
        var second = Bind(new ManualScript { Speed = 20f }, SecondEntityBits);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.DeserializeAll(Snapshot((FirstEntityBits, 1f), (SecondEntityBits, 2f)))
        );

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
            _ => new Dictionary<string, object>(),
            (_, _, _) => { },
            _ => PackageScriptName
        );
        var unowned = new ManualScript();
        InvalidOperationException unownedError = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.SerializeAll()
        );
        Assert.Contains("reported unowned script type", unownedError.Message, StringComparison.Ordinal);
        GC.KeepAlive(unowned);

        ScriptSerializer.ClearGeneratedBindings();
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            _ => new Dictionary<string, object>(),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? ManualScriptName : null
        );
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Package",
            new[] { PackageScriptName },
            _ => new Dictionary<string, object>(),
            (_, _, _) => { },
            script => script.GetType() == typeof(ManualScript) ? PackageScriptName : null
        );
        var multiplyClaimed = new ManualScript();
        InvalidOperationException claimError = Assert.Throws<InvalidOperationException>(() =>
            ScriptSerializer.SerializeAll()
        );
        Assert.Contains("claimed by serializer modules", claimError.Message, StringComparison.Ordinal);
        GC.KeepAlive(multiplyClaimed);
        ScriptSerializer.ClearGeneratedBindings();
    }

    private static void CreateUnrootedScript()
    {
        var _ = new ManualScript();
    }

    private static byte[] Snapshot(params (ulong Entity, float Speed)[] records)
    {
        var entities = new Dictionary<string, object>(StringComparer.Ordinal);
        foreach ((ulong entity, float speed) in records)
        {
            entities.Add(
                entity.ToString(System.Globalization.CultureInfo.InvariantCulture),
                new Dictionary<string, object> { ["Speed"] = (double)speed }
            );
        }
        return BinaryValueWriter.EncodeTable(new Dictionary<string, object> { [ManualScriptName] = entities });
    }

    private static byte[] MalformedSnapshot(string problem)
    {
        string entity = FirstEntityBits.ToString(System.Globalization.CultureInfo.InvariantCulture);
        object record = problem switch
        {
            "does not hold a table of entities" => 3L,
            "has an invalid entity key" => Entities("01", new Dictionary<string, object>()),
            "contains an empty entity identity" => Entities("0", new Dictionary<string, object>()),
            "is not a table of fields" => Entities(entity, 1L),
            _ => Entities(entity, new Dictionary<string, object> { ["Speed"] = 1.0 }),
        };
        if (problem == "not a value tree")
            return new byte[] { 0, 0, 0, 0 };
        string typeName =
            problem == "is not owned by a generated serializer module" ? "Missing.Script" : ManualScriptName;
        return BinaryValueWriter.EncodeTable(new Dictionary<string, object> { [typeName] = record });
    }

    private static Dictionary<string, object> Entities(string entity, object fields) =>
        new Dictionary<string, object> { [entity] = fields };

    private static Dictionary<string, object> WriteManual(AcaciaScript script)
    {
        if (script is not ManualScript manual)
            throw new InvalidOperationException("Manual serializer only supports ManualScript.");
        return new Dictionary<string, object> { ["Speed"] = (double)manual.Speed };
    }

    private static void ReadManual(ManualScript manual, Dictionary<string, object> table)
    {
        if (table.TryGetValue("Speed", out object? speed))
            manual.Speed = (float)(double)speed;
    }

    private static T Bind<T>(T script, ulong entityBits)
        where T : AcaciaScript
    {
        script.Entity = new Entity(entityBits);
        return script;
    }

    private static void RegisterManualSerializer()
    {
        ScriptSerializer.RegisterGeneratedModule(
            "ReloadTests.Entry",
            new[] { ManualScriptName },
            WriteManual,
            (script, table, _) =>
            {
                if (script is ManualScript manual)
                    ReadManual(manual, table);
            },
            script => script is ManualScript ? ManualScriptName : null
        );
    }
}
