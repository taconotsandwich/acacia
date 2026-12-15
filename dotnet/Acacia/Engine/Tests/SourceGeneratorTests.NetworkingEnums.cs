using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Enums on the wire, alone and in arrays, lists and options: each value is
/// its discriminant as a varint, and a received value the enum does not
/// define is an error rather than a silent cast.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string EnumNetworking = """
using System;
using System.Collections.Generic;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    public enum Mood : byte { Calm = 0, Angry = 2, Happy = 5 }

    [Flags]
    public enum Perms { None = 0, Read = 1, Write = 2, Admin = 16 }

    [NetMessage]
    public struct MoodUpdate : INetMessage
    {
        public Mood Current;
        public Mood[] History;
        public List<Mood> Queue;
        public Mood? Next;
        public List<Perms> Grants;
    }

    public sealed partial class Moody : AcaciaScript
    {
        public string Received = "";

        [ServerRpc]
        private void Feel(List<Mood> moods, Perms perms) => Received = string.Join(",", moods) + "|" + perms;
    }

    public static class MoodCodec
    {
        public static byte[] EncodeSample()
        {
            var update = new MoodUpdate
            {
                Current = Mood.Happy,
                History = new[] { Mood.Calm, Mood.Angry },
                Queue = new List<Mood> { Mood.Happy },
                Next = Mood.Angry,
                Grants = new List<Perms> { Perms.Read | Perms.Write, Perms.Admin },
            };
            return Acacia.Engine.Generated.MoodUpdate_Net.Encode(in update);
        }

        public static string Describe(byte[] bytes)
        {
            MoodUpdate update = Acacia.Engine.Generated.MoodUpdate_Net.Decode(bytes);
            return update.Current
                + "|" + string.Join(",", update.History)
                + "|" + string.Join(",", update.Queue)
                + "|" + update.Next
                + "|" + string.Join(";", update.Grants);
        }
    }
}
""";

    [Fact]
    public void EnumCollectionsTravelAsDiscriminantsAndRejectUndefinedValues()
    {
        GeneratorRunResult result = RunNetworkingGenerator(
            EnumNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        ulong signature = XxHash3.HashUtf8(
            "acacia.rpc:seq<enum<Calm=0,Angry=2,Happy=5>>,flags<None=0,Read=1,Write=2,Admin=16>"
        );
        Assert.Contains(
            $"0x{signature:X16}UL",
            Assert.Single(result.GeneratedSources).SourceText.ToString(),
            StringComparison.Ordinal
        );

        var context = new AssemblyLoadContext(
            nameof(EnumCollectionsTravelAsDiscriminantsAndRejectUndefinedValues),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.MoodCodec", throwOnError: true)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("EncodeSample")!.Invoke(null, null));
            Assert.Equal(new byte[] { 0x05, 0x02, 0x00, 0x02, 0x01, 0x05, 0x01, 0x02, 0x02, 0x03, 0x10 }, encoded);
            Assert.Equal(
                "Happy|Calm,Angry|Happy|Angry|Read, Write;Admin",
                codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded })
            );

            void Rejects(byte[] bytes, string enumName, string value)
            {
                var error = Assert.Throws<TargetInvocationException>(() =>
                    codec.GetMethod("Describe")!.Invoke(null, new object[] { bytes })
                );
                var undefined = Assert.IsType<InvalidOperationException>(error.InnerException);
                Assert.Contains($"'{enumName}'", undefined.Message, StringComparison.Ordinal);
                Assert.Contains(value, undefined.Message, StringComparison.Ordinal);
            }
            Rejects(new byte[] { 0x01, 0x00, 0x00, 0x00, 0x00 }, "Game.Mood", "1");
            Rejects(new byte[] { 0x05, 0x01, 0x03, 0x00, 0x00, 0x00 }, "Game.Mood", "3");
            Rejects(new byte[] { 0x05, 0x00, 0x00, 0x01, 0x04, 0x00 }, "Game.Mood", "4");
            Rejects(new byte[] { 0x05, 0x00, 0x00, 0x00, 0x01, 0x04 }, "Game.Perms", "4");

            Type moodyType = assembly.GetType("Game.Moody", throwOnError: true)!;
            var moody = (IGeneratedScriptMethods)Activator.CreateInstance(moodyType)!;
            ulong feel = XxHash3.HashUtf8("Game::Moody::Feel");
            moody.InvokeScriptMethod(
                feel,
                NetworkingIntegrationTests.RpcArguments(new byte[] { 0x02, 0x00, 0x05, 0x13 })
            );
            Assert.Equal("Calm,Happy|Read, Write, Admin", moodyType.GetField("Received")!.GetValue(moody));
            var rpcError = Assert.Throws<InvalidOperationException>(() =>
                moody.InvokeScriptMethod(feel, NetworkingIntegrationTests.RpcArguments(new byte[] { 0x01, 0x07, 0x00 }))
            );
            Assert.Contains("'Game.Mood'", rpcError.Message, StringComparison.Ordinal);
            Assert.Contains("7", rpcError.Message, StringComparison.Ordinal);
        }
        finally
        {
            context.Unload();
        }
    }
}
