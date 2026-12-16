using System.Reflection;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The reload snapshot through this assembly's generated serializer module: one value
/// tree per tracked script, under its type name and entity, read back leniently. The
/// snapshots are pinned in <c>testdata/serialization/hot_reload/</c>.
/// </summary>
[Collection(ScriptReloadCollection.Name)]
public class ReloadSnapshotTests
{
    private const string ScriptName = "Acacia.Engine.Tests.TreeScriptRoot";
    private const ulong EntityBits = 0x0000_0003_0000_0077;
    private const string EntityKey = "12884902007";
    private const string IconId = "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9";

    [Fact]
    public void SerializeAll_MatchesTheSnapshotFixture()
    {
        ScriptSerializer.ClearGeneratedBindings();
        try
        {
            TestScriptModule.Register();
            TreeScriptRoot script = Bind(
                new TreeScriptRoot { Icon = new TreeScriptAsset { Id = AssetId.Parse(IconId) } }
            );

            byte[] fixture = SerializationFixtures.AssertBytes(
                "hot_reload/script_snapshot.aval",
                ScriptSerializer.SerializeAll()
            );

            Dictionary<string, object> document = BinaryValueReader.DecodeTable(fixture);
            GC.KeepAlive(script);

            Assert.Equal(new[] { ScriptName }, document.Keys);
            var entities = Assert.IsType<Dictionary<string, object>>(document[ScriptName]);
            Assert.Equal(new[] { EntityKey }, entities.Keys);
            var fields = Assert.IsType<Dictionary<string, object>>(entities[EntityKey]);
            Assert.Equal(2, fields.Count);
            Assert.Equal(IconId, fields["icon"]);
            Assert.Equal(string.Empty, fields["_backup"]);
        }
        finally
        {
            ScriptSerializer.ClearGeneratedBindings();
        }
    }

    [Fact]
    public void DeserializeAll_ReadsAChangedScriptsFixtureLeniently()
    {
        ScriptSerializer.ClearGeneratedBindings();
        try
        {
            TestScriptModule.Register();
            var backup = new TreeScriptAsset();
            TreeScriptRoot script = Bind(new TreeScriptRoot { Icon = new TreeScriptAsset(), Backup = backup });
            // The snapshot an earlier build of the script wrote: it had a Removed field and a
            // _backup that held a number.
            var document = new Dictionary<string, object>
            {
                [ScriptName] = new Dictionary<string, object>
                {
                    [EntityKey] = new Dictionary<string, object>
                    {
                        ["icon"] = string.Empty,
                        ["Removed"] = true,
                        ["_backup"] = 7L,
                    },
                },
            };
            byte[] snapshot = SerializationFixtures.AssertBytes(
                "hot_reload/script_snapshot_changed.aval",
                BinaryValueWriter.EncodeTable(document)
            );

            ScriptSerializer.DeserializeAll(snapshot);

            Assert.Null(script.Icon);
            Assert.Same(backup, script.Backup);
        }
        finally
        {
            ScriptSerializer.ClearGeneratedBindings();
        }
    }

    private static T Bind<T>(T script)
        where T : AcaciaScript
    {
        script.Entity = new EntityRef(new Entity { Bits = EntityBits });
        return script;
    }

    /// <summary>
    /// This assembly's generated serializer module. The engine assembly exposes its own
    /// <c>Acacia.Engine.GeneratedScriptSerializer</c> to these tests, so naming the type
    /// directly would bind ambiguously (CS0436).
    /// </summary>
    internal static class TestScriptModule
    {
        internal static void Register() =>
            typeof(ReloadSnapshotTests)
                .Assembly.GetType("Acacia.Engine.GeneratedScriptSerializer", throwOnError: true)!
                .GetMethod("Register", BindingFlags.NonPublic | BindingFlags.Static)!
                .Invoke(null, null);
    }
}
