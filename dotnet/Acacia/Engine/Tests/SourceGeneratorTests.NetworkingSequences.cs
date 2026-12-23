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
/// Sequences whose elements take no bytes on the wire: a field-less
/// [Serializable] struct, or an <see cref="INetSerializable"/> that writes
/// nothing. Their length is not bounded by the bytes left, so one payload may
/// hold at most <see cref="PostcardReader.MaxEmptyElements"/> of them.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string EmptyElementNetworking = """
using System;
using System.Collections.Generic;
using System.Globalization;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    [Serializable]
    public struct Marker
    {
    }

    public struct Silent : INetSerializable
    {
        public void Write(ref NetWriter writer) { }
        public void Read(ref NetReader reader) { }
    }

    public struct Tiny : INetSerializable
    {
        public byte Value;
        public void Write(ref NetWriter writer) => writer.WriteU8(Value);
        public void Read(ref NetReader reader) => Value = reader.ReadU8();
    }

    [NetMessage]
    public struct Markers : INetMessage
    {
        public List<Marker> Items;
        public Silent[] Silent;
        public Tiny[] Tiny;
    }

    public sealed partial class Tally : AcaciaScript
    {
        public int Received = -1;

        [ServerRpc]
        private void Count(Marker[] markers) => Received = markers.Length;
    }

    public static class MarkersCodec
    {
        public static byte[] Encode(int markers, int silent, int tiny)
        {
            var message = new Markers
            {
                Items = new List<Marker>(new Marker[markers]),
                Silent = new Silent[silent],
                Tiny = new Tiny[tiny],
            };
            return Acacia.Engine.Generated.Markers_Net.Encode(in message);
        }

        public static string Describe(byte[] bytes)
        {
            Markers message = Acacia.Engine.Generated.Markers_Net.Decode(bytes);
            return string.Join(",", message.Items.Count, message.Silent.Length, message.Tiny.Length);
        }
    }
}
""";

    [Fact]
    public void SequencesOfEmptyElementsRoundTripPastTheBytesLeft()
    {
        RunNetworkingGenerator(
            EmptyElementNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext(
            nameof(SequencesOfEmptyElementsRoundTripPastTheBytesLeft),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.MarkersCodec", throwOnError: true)!;
            // Elements that do take bytes are not drawn from the empty budget,
            // however many a hand-written codec sends.
            int tiny = PostcardReader.MaxEmptyElements + 1;
            byte[] encoded = Assert.IsType<byte[]>(
                codec.GetMethod("Encode")!.Invoke(null, new object[] { 1000, 2000, tiny })
            );
            Assert.Equal($"1000,2000,{tiny}", codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded }));

            var rpc = new PostcardWriter(8);
            rpc.WriteSeqLen(300);
            Type tallyType = assembly.GetType("Game.Tally", throwOnError: true)!;
            var tally = (IGeneratedScriptMethods)Activator.CreateInstance(tallyType)!;
            tally.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Tally::Count"),
                NetworkingIntegrationTests.RpcArguments(rpc.ToArray())
            );
            Assert.Equal(300, tallyType.GetField("Received")!.GetValue(tally));
        }
        finally
        {
            context.Unload();
        }
    }

    [Fact]
    public void EmptyElementsBeyondThePayloadBudgetAreRejected()
    {
        RunNetworkingGenerator(
            EmptyElementNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext(
            nameof(EmptyElementsBeyondThePayloadBudgetAreRejected),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            MethodInfo describe = assembly.GetType("Game.MarkersCodec", throwOnError: true)!.GetMethod("Describe")!;

            static byte[] Lengths(int markers, int silent)
            {
                var writer = new PostcardWriter(16);
                writer.WriteSeqLen(markers);
                writer.WriteSeqLen(silent);
                writer.WriteSeqLen(0);
                return writer.ToArray();
            }

            int half = PostcardReader.MaxEmptyElements / 2;
            Assert.Equal($"{half},{half},0", describe.Invoke(null, new object[] { Lengths(half, half) }));

            // The budget covers the whole payload, not each sequence, so
            // nesting or repeating sequences cannot multiply it.
            foreach (byte[] payload in new[] { Lengths(int.MaxValue, 0), Lengths(half, half + 1) })
            {
                TargetInvocationException thrown = Assert.Throws<TargetInvocationException>(() =>
                    describe.Invoke(null, new object[] { payload })
                );
                Assert.IsType<InvalidOperationException>(thrown.InnerException);
            }

            var rpc = new PostcardWriter(8);
            rpc.WriteSeqLen(PostcardReader.MaxEmptyElements + 1);
            byte[] arguments = NetworkingIntegrationTests.RpcArguments(rpc.ToArray());
            Type tallyType = assembly.GetType("Game.Tally", throwOnError: true)!;
            var tally = (IGeneratedScriptMethods)Activator.CreateInstance(tallyType)!;
            Assert.Throws<InvalidOperationException>(() =>
                tally.InvokeScriptMethod(XxHash3.HashUtf8("Game::Tally::Count"), arguments)
            );
            Assert.Equal(-1, tallyType.GetField("Received")!.GetValue(tally));
        }
        finally
        {
            context.Unload();
        }
    }
}
