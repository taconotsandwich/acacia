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
/// Closed generic [Serializable] structs on the wire: each closed type a
/// message or RPC reaches gets its own codec, named for its canonical name.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string GenericStructNetworking = """
using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    [Serializable]
    public struct Range<T>
    {
        public T Min;
        [SerializeField] private T max;

        public T Max { get => max; set => max = value; }

        public override string ToString() => FormattableString.Invariant($"{Min}..{max}");
    }

    [Serializable]
    public struct Tagged<T>
    {
        public string Tag;
        public T Value;
    }

    [NetMessage]
    public struct Window : INetMessage
    {
        public Range<short> HpWindow;
        public Range<float> Speed;
        public List<Range<short>> Bands;
        public Tagged<Range<short>> Labelled;
    }

    public sealed partial class Gate : AcaciaScript
    {
        public string Received = "";

        [ServerRpc]
        private void Open(Range<short> window, Tagged<int>[] tags) =>
            Received = window + "|" + string.Join(",", tags.Select(tag => tag.Tag + "=" + tag.Value));
    }

    public static class WindowCodec
    {
        public static byte[] EncodeSample()
        {
            var window = new Window
            {
                HpWindow = new Range<short> { Min = -3, Max = 7 },
                Speed = new Range<float> { Min = 0.5f, Max = 2f },
                Bands = new List<Range<short>> { new Range<short> { Min = 1, Max = 2 } },
                Labelled = new Tagged<Range<short>> { Tag = "a", Value = new Range<short> { Min = 4, Max = 5 } },
            };
            return Acacia.Engine.Generated.Window_Net.Encode(in window);
        }

        public static string Describe(byte[] bytes)
        {
            Window window = Acacia.Engine.Generated.Window_Net.Decode(bytes);
            return window.HpWindow
                + "|" + window.Speed
                + "|" + string.Join(",", window.Bands)
                + "|" + window.Labelled.Tag
                + "=" + window.Labelled.Value;
        }
    }
}
""";

    [Fact]
    public void ClosedGenericStructsGetOneCodecPerClosedType()
    {
        GeneratorRunResult result = RunNetworkingGenerator(
            GenericStructNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
        foreach (
            string codec in new[]
            {
                "Game_002ERange_003CSystem_002EInt16_003E",
                "Game_002ERange_003CSystem_002ESingle_003E",
                "Game_002ETagged_003CGame_002ERange_003CSystem_002EInt16_003E_003E",
                "Game_002ETagged_003CSystem_002EInt32_003E",
            }
        )
        {
            Assert.Contains($"internal static void Write_{codec}(", registration, StringComparison.Ordinal);
        }
        ulong signature = XxHash3.HashUtf8("acacia.rpc:struct<Min:i16,max:i16>,seq<struct<Tag:string,Value:i32>>");
        Assert.Contains($"0x{signature:X16}UL", registration, StringComparison.Ordinal);

        var message = new PostcardWriter(64);
        message.WriteI16(-3);
        message.WriteI16(7);
        message.WriteF32(0.5f);
        message.WriteF32(2f);
        message.WriteSeqLen(1);
        message.WriteI16(1);
        message.WriteI16(2);
        message.WriteString("a");
        message.WriteI16(4);
        message.WriteI16(5);
        byte[] expected = message.ToArray();

        var rpc = new PostcardWriter(64);
        rpc.WriteI16(10);
        rpc.WriteI16(20);
        rpc.WriteSeqLen(2);
        rpc.WriteString("x");
        rpc.WriteI32(-1);
        rpc.WriteString("y");
        rpc.WriteI32(300);
        byte[] rpcPayload = rpc.ToArray();

        var context = new AssemblyLoadContext(
            nameof(ClosedGenericStructsGetOneCodecPerClosedType),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.WindowCodec", throwOnError: true)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("EncodeSample")!.Invoke(null, null));
            Assert.Equal(Convert.ToHexString(expected), Convert.ToHexString(encoded));
            Assert.Equal(
                "-3..7|0.5..2|1..2|a=4..5",
                codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded })
            );

            Type gateType = assembly.GetType("Game.Gate", throwOnError: true)!;
            var gate = (IGeneratedScriptMethods)Activator.CreateInstance(gateType)!;
            gate.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Gate::Open"),
                NetworkingIntegrationTests.RpcArguments(rpcPayload)
            );
            Assert.Equal("10..20|x=-1,y=300", gateType.GetField("Received")!.GetValue(gate));
        }
        finally
        {
            context.Unload();
        }
    }
}
