using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Structs that implement <see cref="INetSerializable"/> go on the wire
/// through their own Write and Read, wherever a message, struct or RPC sends
/// them, and in place of the codec a [Serializable] struct would get.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string CustomNetworking = """
using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    public struct Packed : INetSerializable
    {
        public int Health;
        public string Name;

        public void Write(ref NetWriter writer)
        {
            writer.WriteU8(checked((byte)Health));
            writer.WriteString(Name);
        }

        public void Read(ref NetReader reader)
        {
            Health = reader.ReadU8();
            Name = reader.ReadString();
        }

        public override string ToString() => Name + ":" + Health;
    }

    [Serializable]
    public struct Versioned : INetSerializable
    {
        public short A;
        public short B;

        public void Write(ref NetWriter writer)
        {
            writer.WriteU8(1);
            writer.WriteI16(B);
            writer.WriteI16(A);
        }

        public void Read(ref NetReader reader)
        {
            byte version = reader.ReadU8();
            if (version != 1)
                throw new InvalidOperationException("Unknown version " + version + ".");
            B = reader.ReadI16();
            A = reader.ReadI16();
        }

        public override string ToString() => A + "/" + B;
    }

    [Serializable]
    public struct Holder
    {
        public Packed Inner;
    }

    [NetMessage]
    public struct Roster : INetMessage
    {
        public Packed Captain;
        public Versioned Version;
        public List<Packed> Crew;
        public Packed? Reserve;
        public Holder Holder;
    }

    public sealed partial class Clerk : AcaciaScript
    {
        public string Received = "";

        [ServerRpc]
        private void File(Packed entry, Versioned[] versions) =>
            Received = entry + "|" + string.Join(",", versions);
    }

    public static class RosterCodec
    {
        public static byte[] EncodeSample()
        {
            var roster = new Roster
            {
                Captain = new Packed { Health = 200, Name = "cap" },
                Version = new Versioned { A = -2, B = 3 },
                Crew = new List<Packed> { new Packed { Health = 7, Name = "c" } },
                Reserve = new Packed { Health = 9, Name = "r" },
                Holder = new Holder { Inner = new Packed { Health = 3, Name = "h" } },
            };
            return Acacia.Engine.Generated.Roster_Net.Encode(in roster);
        }

        public static string Describe(byte[] bytes)
        {
            Roster roster = Acacia.Engine.Generated.Roster_Net.Decode(bytes);
            return string.Join(
                "|",
                roster.Captain,
                roster.Version,
                string.Join(",", roster.Crew),
                roster.Reserve,
                roster.Holder.Inner);
        }
    }
}
""";

    [Fact]
    public void NetSerializableTypesUseTheirOwnCodecFirst()
    {
        GeneratorRunResult result = RunNetworkingGenerator(
            CustomNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.DoesNotContain("Write_Game_002EVersioned(", registration, StringComparison.Ordinal);
        ulong signature = XxHash3.HashUtf8(
            "acacia.rpc:netserializable<Game.Packed>,seq<netserializable<Game.Versioned>>"
        );
        Assert.Contains($"0x{signature:X16}UL", registration, StringComparison.Ordinal);

        var message = new PostcardWriter(64);
        message.WriteU8(200);
        message.WriteString("cap");
        message.WriteU8(1);
        message.WriteI16(3);
        message.WriteI16(-2);
        message.WriteSeqLen(1);
        message.WriteU8(7);
        message.WriteString("c");
        message.WriteOptionTag(true);
        message.WriteU8(9);
        message.WriteString("r");
        message.WriteU8(3);
        message.WriteString("h");
        byte[] expected = message.ToArray();

        var rpc = new PostcardWriter(64);
        rpc.WriteU8(42);
        rpc.WriteString("e");
        rpc.WriteSeqLen(1);
        rpc.WriteU8(1);
        rpc.WriteI16(6);
        rpc.WriteI16(5);
        byte[] rpcPayload = rpc.ToArray();

        var context = new AssemblyLoadContext(nameof(NetSerializableTypesUseTheirOwnCodecFirst), isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.RosterCodec", throwOnError: true)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("EncodeSample")!.Invoke(null, null));
            Assert.Equal(Convert.ToHexString(expected), Convert.ToHexString(encoded));
            Assert.Equal(
                "cap:200|-2/3|c:7|r:9|h:3",
                codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded })
            );

            Type clerkType = assembly.GetType("Game.Clerk", throwOnError: true)!;
            var clerk = (IGeneratedScriptMethods)Activator.CreateInstance(clerkType)!;
            clerk.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Clerk::File"),
                NetworkingIntegrationTests.RpcArguments(rpcPayload)
            );
            Assert.Equal("e:42|5/6", clerkType.GetField("Received")!.GetValue(clerk));
        }
        finally
        {
            context.Unload();
        }
    }
}
