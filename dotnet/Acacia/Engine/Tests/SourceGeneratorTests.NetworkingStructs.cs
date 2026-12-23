using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using System.Text.Json;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Nested [Serializable] structs on the wire: message fields, RPC parameters
/// and lists or arrays of them, sent positionally in declaration order.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string NestedStructNetworking = """
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    [Serializable]
    public struct Badge
    {
        public byte Level;
    }

    [Serializable]
    public struct MemberState
    {
        public int Hp;
        [SerializeField] private float shield;
        public string Name;
        public Badge Badge;
        [NonSerialized] public int LocalOnly;

        public float Shield { get => shield; set => shield = value; }

        public string Describe() =>
            string.Join(
                ",",
                Hp.ToString(CultureInfo.InvariantCulture),
                shield.ToString(CultureInfo.InvariantCulture),
                Name,
                Badge.Level.ToString(CultureInfo.InvariantCulture),
                LocalOnly.ToString(CultureInfo.InvariantCulture));
    }

    [NetMessage]
    public struct PartyUpdate : INetMessage
    {
        public MemberState Leader;
        public List<MemberState> Members;
        public MemberState[] Reserve;
    }

    public sealed partial class Party : AcaciaScript
    {
        public string Received = "";

        [ServerRpc]
        private void Sync(MemberState state, List<MemberState> states) =>
            Received = state.Describe() + "|" + string.Join(";", states.Select(member => member.Describe()));
    }

    public static class PartyCodec
    {
        public static byte[] EncodeSample()
        {
            var leader = new MemberState
            {
                Hp = 5, Name = "a", Badge = new Badge { Level = 2 }, LocalOnly = 9, Shield = 0.5f,
            };
            var member = new MemberState { Hp = -1, Name = "", Badge = new Badge { Level = 3 }, Shield = 1f };
            var update = new PartyUpdate
            {
                Leader = leader, Members = new List<MemberState> { member }, Reserve = new MemberState[0],
            };
            return Acacia.Engine.Generated.PartyUpdate_Net.Encode(in update);
        }

        public static string Describe(byte[] bytes)
        {
            PartyUpdate update = Acacia.Engine.Generated.PartyUpdate_Net.Decode(bytes);
            return update.Leader.Describe()
                + "|" + string.Join(";", update.Members.Select(member => member.Describe()))
                + "|" + update.Reserve.Length.ToString(CultureInfo.InvariantCulture);
        }
    }
}
""";

    /// The members of <c>MemberState</c> in declaration order, as the sender writes them.
    private static void WriteMember(ref PostcardWriter writer, int hp, float shield, string name, byte level)
    {
        writer.WriteI32(hp);
        writer.WriteF32(shield);
        writer.WriteString(name);
        writer.WriteU8(level);
    }

    [Fact]
    public void NestedSerializableStructsTravelInMessagesAndRpcParameters()
    {
        RunNetworkingGenerator(
            NestedStructNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var message = new PostcardWriter(64);
        WriteMember(ref message, 5, 0.5f, "a", 2);
        message.WriteSeqLen(1);
        WriteMember(ref message, -1, 1f, "", 3);
        message.WriteSeqLen(0);
        byte[] expected = message.ToArray();

        var rpc = new PostcardWriter(64);
        WriteMember(ref rpc, 7, 0.25f, "lead", 1);
        rpc.WriteSeqLen(2);
        WriteMember(ref rpc, 8, 0f, "x", 0);
        WriteMember(ref rpc, 9, 1f, "y", 255);
        byte[] rpcPayload = rpc.ToArray();

        var context = new AssemblyLoadContext(
            nameof(NestedSerializableStructsTravelInMessagesAndRpcParameters),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.PartyCodec", throwOnError: true)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("EncodeSample")!.Invoke(null, null));
            Assert.Equal(expected, encoded);
            Assert.Equal(
                "5,0.5,a,2,0|-1,1,,3,0|0",
                codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded })
            );

            Type partyType = assembly.GetType("Game.Party", throwOnError: true)!;
            var party = (IGeneratedScriptMethods)Activator.CreateInstance(partyType)!;
            party.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Party::Sync"),
                NetworkingIntegrationTests.RpcArguments(rpcPayload)
            );
            Assert.Equal("7,0.25,lead,1,0|8,0,x,0,0;9,1,y,255,0", partyType.GetField("Received")!.GetValue(party));
        }
        finally
        {
            context.Unload();
        }
    }

    [Fact]
    public void NestedStructFromAnotherAssemblySendsItsPublicFieldsOnly()
    {
        MetadataReference shared = CompileReference(
            "SharedStructs",
            """
            namespace Shared
            {
                [System.Serializable]
                public struct Stats
                {
                    public int Strength;
                    internal int Hidden;
                    public float Speed;
                }
            }
            """
        );
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game
            {
                [NetMessage]
                public struct StatsUpdate : INetMessage { public Shared.Stats Stats; }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(
            userCode,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics,
            shared
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("value.@Strength", registration, StringComparison.Ordinal);
        Assert.Contains("value.@Speed", registration, StringComparison.Ordinal);
        Assert.DoesNotContain("Hidden", registration, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("public Loadout Value;", "'Game.Loadout' is a class")]
    [InlineData("public System.Collections.Generic.HashSet<int> Value;", "HashSet<T> cannot be sent")]
    [InlineData(
        "public System.Collections.Generic.Dictionary<int, int> Value;",
        "Dictionary<TKey, TValue> cannot be sent"
    )]
    [InlineData(
        "public System.Collections.Generic.List<System.Collections.Generic.List<int>> Value;",
        "a list directly inside a list cannot be sent"
    )]
    [InlineData("public int[][] Value;", "a list directly inside a list cannot be sent")]
    [InlineData("[Reference] public IAbility Value;", "[Reference] fields cannot be sent")]
    [InlineData("public Plain Value;", "'Game.Plain' is not marked [Serializable]")]
    [InlineData(
        "public Holder Value;",
        "field 'Set' of 'Game.Holder' has type 'System.Collections.Generic.HashSet<System.Int32>': HashSet<T> cannot "
            + "be sent"
    )]
    [InlineData(
        "public Loop Value;",
        "'Game.Loop' holds itself outside any list or array; a struct cycle must pass through a list or array, as a "
            + "nullable holds its value inline"
    )]
    [InlineData(
        "public Chain Value;",
        "field 'Next' of 'Game.Chain' has type 'System.Nullable<Game.Chain>': 'Game.Chain' holds itself outside any "
            + "list or array"
    )]
    [InlineData(
        "public Ping Value;",
        "field 'Back' of 'Game.Pong' has type 'System.Nullable<Game.Ping>': 'Game.Ping' holds itself outside any list "
            + "or array"
    )]
    [InlineData("public Grow<int> Value;", "nests generic type arguments more than 8 deep")]
    public void UnsupportedNetworkFieldNamesTheFieldTheTypeAndTheReason(string field, string reason)
    {
        string userCode = $$"""
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game
            {
                [Serializable] public class Loadout { public int Slots; }
                public interface IAbility { }
                public struct Plain { public int A; }
                [Serializable] public struct Holder { public HashSet<int> Set; }
                [Serializable] public struct Loop { public Loop Inner; }
                [Serializable] public struct Chain { public Chain? Next; }
                [Serializable] public struct Ping { public Pong? Next; }
                [Serializable] public struct Pong { public Ping? Back; }
                [Serializable] public struct Grow<T> { public Grow<Grow<T>>[] Next; }

                [NetMessage]
                public struct Broken : INetMessage { {{field}} }

                public sealed partial class Caster : AcaciaScript
                {
                    [ServerRpc]
                    private void Cast(Loadout loadout) { }
                }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic unsupported = Assert.Single(diagnostics, d =>
            d.Id == "ACASER001" && d.GetMessage().StartsWith("Field ", StringComparison.Ordinal)
        );
        string text = unsupported.GetMessage();
        Assert.StartsWith("Field 'Value' on 'Game.Broken' uses '", text, StringComparison.Ordinal);
        Assert.Contains("which a network message cannot store: ", text, StringComparison.Ordinal);
        Assert.Contains(reason, text, StringComparison.Ordinal);

        Diagnostic parameter = Assert.Single(diagnostics, d =>
            d.Id == "ACASER001" && d.GetMessage().StartsWith("Parameter ", StringComparison.Ordinal)
        );
        Assert.Equal(
            "Parameter 'loadout' on 'Game.Caster.Cast' uses 'Game.Loadout', which an RPC cannot store: 'Game.Loadout' "
                + "is a class; the wire sends [Serializable] structs by value",
            parameter.GetMessage()
        );
        Assert.DoesNotContain(result.GeneratedSources, source =>
            source.SourceText.ToString().Contains("SendCast", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void MathStructsMatchOnlyTheFrameworkTypes()
    {
        // A project type that takes a framework math type's name is a struct
        // like any other, not the f32 wire form of the real one.
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace System.Numerics
            {
                public struct Vector3 { public int X; }
            }

            namespace Game
            {
                [NetMessage]
                public struct Aim : INetMessage { public System.Numerics.Vector3 Direction; }
            }
            """;

        RunNetworkingGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic unsupported = Assert.Single(diagnostics, d => d.Id == "ACASER001");
        Assert.Contains(
            "'System.Numerics.Vector3' is not marked [Serializable]",
            unsupported.GetMessage(),
            StringComparison.Ordinal
        );
    }

    [Fact]
    public void ReplicatedNestedStructFieldsUseNativeEcsStorage()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game;

            [Serializable] public struct Badge { public byte Level; }
            [Serializable] public struct MemberState { public int Hp; public Badge Badge; }

            public partial class PartyState : AcaciaScript
            {
                [Replicated] public MemberState Leader;
                [Replicated] public List<MemberState> Members = new();
                [Replicated] public MemberState[] Reserve = [];
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACACIA015");
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string source = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument manifest = JsonDocument.Parse(ExtractGeneratedConstString(source, "Json"));
        JsonElement type = Assert.Single(manifest.RootElement.GetProperty("types").EnumerateArray());
        JsonElement[] fields = type.GetProperty("fixedFields")
            .EnumerateArray()
            .Concat(type.GetProperty("dynamicFields").EnumerateArray())
            .ToArray();
        static string Root(JsonElement field) =>
            field.TryGetProperty("memberPath", out JsonElement path) && path.GetArrayLength() > 0
                ? path[0].GetString()!
                : field.GetProperty("name").GetString()!;
        foreach (string name in new[] { "Leader", "Members", "Reserve" })
        {
            JsonElement[] matching = fields.Where(field => Root(field) == name).ToArray();
            Assert.NotEmpty(matching);
            Assert.All(matching, field => Assert.True(field.GetProperty("replicated").GetBoolean(), name));
        }
    }
}
