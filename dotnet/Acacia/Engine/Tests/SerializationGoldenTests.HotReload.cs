using System.Reflection;
using System.Text;
using Acacia.Engine.Serialization;
using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

// Top-level partial script so this assembly's generated serializer module owns
// it. Only the bare asset reference is written inline through WriteField; the
// scalar and the node reference are native-backed and stay out of the payload.
internal partial class HotReloadPinScript : AcaciaScript
{
    public float Speed;
#pragma warning disable CS0649 // Native-backed: the engine binds it, nothing here assigns it.
    public Node? Target;
#pragma warning restore CS0649
    public TextureAsset? Icon;
}

/// <summary>
/// Hot-reload framing written by <see cref="ScriptSerializer.SerializeAll"/> and
/// this assembly's generated <c>GeneratedScriptSerializer</c>: an <c>i32</c>
/// instance count, then per instance <c>u64</c> entity bits, the type name as a
/// <see cref="BinaryWriter"/> string, an <c>i32</c> field count and one
/// <c>WriteField</c> record (name, <c>i32</c> length, bytes) per field.
/// Fixtures live in <c>testdata/serialization/hot_reload/</c>.
/// </summary>
public partial class SerializationGoldenTests
{
    private const ulong PinEntityBits = 0x0000_0002_0000_0042;
    private const string PinScriptName = "Acacia.Engine.Tests.HotReloadPinScript";

    private static readonly UTF8Encoding StrictUtf8 = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    [Fact]
    public void HotReload_GeneratedPayloadEncodesToItsFixture()
    {
        var script = new HotReloadPinScript { Speed = 3.5f };
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, StrictUtf8, leaveOpen: true))
            PinModule.SerializePayload(script, writer);

        byte[] fixture = SerializationFixtures.AssertBytes("hot_reload/payload.bin", stream.ToArray());

        // Only the bare asset goes inline; Speed and the node reference are native-backed.
        Assert.Equal(new[] { "Icon" }, ReadFieldNames(fixture));
    }

    [Fact]
    public void HotReload_SnapshotEncodesToItsFixture()
    {
        ScriptSerializer.ClearGeneratedBindings();
        try
        {
            PinModule.Register();
            HotReloadPinScript script = BindPin(new HotReloadPinScript { Speed = 3.5f });

            byte[] fixture = SerializationFixtures.AssertBytes("hot_reload/snapshot.bin", ScriptSerializer.SerializeAll());
            GC.KeepAlive(script);

            using var reader = new BinaryReader(new MemoryStream(fixture), StrictUtf8);
            Assert.Equal(1, reader.ReadInt32());
            Assert.Equal(PinEntityBits, reader.ReadUInt64());
            Assert.Equal(PinScriptName, reader.ReadString());
            byte[] payload = reader.ReadBytes(fixture.Length - (int)reader.BaseStream.Position);
            SerializationFixtures.AssertShared("hot_reload/payload.bin", payload);
        }
        finally
        {
            ScriptSerializer.ClearGeneratedBindings();
        }
    }

    [Fact]
    public void HotReload_SnapshotFixtureDecodesIntoTheTrackedScript()
    {
        ScriptSerializer.ClearGeneratedBindings();
        try
        {
            PinModule.Register();
            HotReloadPinScript script = BindPin(new HotReloadPinScript { Speed = 9f });

            ScriptSerializer.DeserializeAll(SerializationFixtures.Read("hot_reload/snapshot.bin"));

            // The fixture carries an empty Icon id; Target and Speed are native-backed and untouched.
            Assert.Null(script.Target);
            Assert.Null(script.Icon);
            Assert.Equal(9f, script.Speed);
        }
        finally
        {
            ScriptSerializer.ClearGeneratedBindings();
        }
    }

    /// <summary>
    /// A payload with a removed field and an empty field around a known one:
    /// the owning type skips unknown names, and a type outside the module (an
    /// engine script) skips every field through <c>SkipFields</c>.
    /// </summary>
    [Fact]
    public void HotReload_UnknownFieldsAndUnknownTypesAreSkipped()
    {
        using var stream = new MemoryStream();
        using (var writer = new BinaryWriter(stream, StrictUtf8, leaveOpen: true))
        {
            writer.Write(3);
            writer.Write("Removed");
            writer.Write(8);
            writer.Write(0x0123_4567_89AB_CDEFL);
            writer.Write("Icon");
            writer.Write(4);
            writer.Write(0);
            writer.Write("Empty");
            writer.Write(0);
        }
        byte[] fixture = SerializationFixtures.AssertBytes("hot_reload/unknown_fields.bin", stream.ToArray());

        Assert.Equal(fixture.Length, DeserializeFixture(new HotReloadPinScript(), fixture));
        Assert.Equal(fixture.Length, DeserializeFixture(new TimelinePlayer(), fixture));
    }

    private static long DeserializeFixture(AcaciaScript script, byte[] fixture)
    {
        using var reader = new BinaryReader(new MemoryStream(fixture), StrictUtf8);
        int count = reader.ReadInt32();
        PinModule.DeserializeFields(script, reader, count);
        return reader.BaseStream.Position;
    }

    private static HotReloadPinScript BindPin(HotReloadPinScript script)
    {
        script.Entity = new EntityRef(new Entity { Bits = PinEntityBits });
        return script;
    }

    private static List<string> ReadFieldNames(byte[] payload)
    {
        using var reader = new BinaryReader(new MemoryStream(payload), StrictUtf8);
        int count = reader.ReadInt32();
        var names = new List<string>(count);
        for (int i = 0; i < count; i++)
        {
            names.Add(reader.ReadString());
            reader.ReadBytes(reader.ReadInt32());
        }
        Assert.Equal(payload.Length, reader.BaseStream.Position);
        return names;
    }

    /// <summary>
    /// This assembly's generated serializer module. The engine assembly exposes
    /// its own <c>Acacia.Engine.GeneratedScriptSerializer</c> to these tests, so
    /// naming the type directly would bind ambiguously (CS0436).
    /// </summary>
    private static class PinModule
    {
        private static readonly Type Serializer = typeof(HotReloadPinScript).Assembly
            .GetType("Acacia.Engine.GeneratedScriptSerializer", throwOnError: true)!;

        internal static readonly Action Register = Method<Action>("Register");

        internal static readonly Action<AcaciaScript, BinaryWriter> SerializePayload =
            Method<Action<AcaciaScript, BinaryWriter>>("SerializePayload");

        internal static readonly Action<AcaciaScript, BinaryReader, int> DeserializeFields =
            Method<Action<AcaciaScript, BinaryReader, int>>("DeserializeFields");

        private static T Method<T>(string name) where T : Delegate =>
            Serializer.GetMethod(name, BindingFlags.NonPublic | BindingFlags.Static)!.CreateDelegate<T>();
    }
}
