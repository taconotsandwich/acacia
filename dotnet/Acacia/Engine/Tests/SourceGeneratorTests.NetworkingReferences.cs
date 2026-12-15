using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="EntityRef"/>, <see cref="AssetRef{T}"/> and <see cref="Color"/>
/// in messages, nested structs, collections and RPC parameters: generated
/// code writes each through its one runtime wire form
/// (<see cref="NetworkingWireFormTests"/> pins those bytes against Rust).
/// </summary>
public partial class SourceGeneratorTests
{
    private const string ReferenceNetworking = """
using System;
using System.Collections.Generic;
using System.Linq;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;

namespace Game
{
    public sealed class Icon : Asset { }

    [Serializable]
    public struct Squad
    {
        public EntityRef Leader;
        public Color Banner;
    }

    [NetMessage]
    public struct Rally : INetMessage
    {
        public EntityRef Leader;
        public List<EntityRef> Members;
        public EntityRef? Target;
        public AssetRef<Icon> Icon;
        public AssetRef<Icon>[] Icons;
        public Color Tint;
        public List<Color> Palette;
        public Squad Squad;
    }

    public sealed partial class Painter : AcaciaScript
    {
        public string Received = "";

        [ServerRpc]
        private void Paint(Color color, List<AssetRef<Icon>> icons, EntityRef target) =>
            Received = color + "|" + string.Join(",", icons) + "|" + (target == default);
    }

    public static class RallyCodec
    {
        public static readonly Guid IconId = Guid.Parse("5f0c1e2d-3b4a-4c5d-8e6f-708192a3b4c5");

        public static byte[] EncodeSample()
        {
            var icon = AssetRef<Icon>.From(IconId);
            var rally = new Rally
            {
                Members = new List<EntityRef> { default },
                Target = default(EntityRef),
                Icon = icon,
                Icons = new[] { icon, AssetRef<Icon>.Empty },
                Tint = new Color(1f, 0.5f, 0.25f),
                Palette = new List<Color> { Color.Red },
                Squad = new Squad { Banner = Color.Blue },
            };
            return Acacia.Engine.Generated.Rally_Net.Encode(in rally);
        }

        public static string Describe(byte[] bytes)
        {
            Rally rally = Acacia.Engine.Generated.Rally_Net.Decode(bytes);
            return string.Join("|",
                rally.Leader == default,
                string.Join(",", rally.Members.Select(member => member == default)),
                rally.Target.HasValue && rally.Target.Value == default,
                rally.Icon,
                string.Join(",", rally.Icons),
                rally.Tint,
                string.Join(",", rally.Palette),
                rally.Squad.Leader == default,
                rally.Squad.Banner);
        }
    }
}
""";

    [Fact]
    public void EngineReferenceTypesTravelThroughTheirRuntimeWireForms()
    {
        GeneratorRunResult result = RunNetworkingGenerator(
            ReferenceNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
        ulong signature = XxHash3.HashUtf8("acacia.rpc:color,seq<assetref>,entityref");
        Assert.Contains($"0x{signature:X16}UL", registration, StringComparison.Ordinal);

        var iconId = new AssetId(Guid.Parse("5f0c1e2d-3b4a-4c5d-8e6f-708192a3b4c5"));
        var message = new PostcardWriter(128);
        message.WriteEntityRef(default);
        message.WriteSeqLen(1);
        message.WriteEntityRef(default);
        message.WriteOptionTag(true);
        message.WriteEntityRef(default);
        message.WriteAssetId(iconId);
        message.WriteSeqLen(2);
        message.WriteAssetId(iconId);
        message.WriteAssetId(AssetId.Empty);
        message.WriteColor(new Color(1f, 0.5f, 0.25f));
        message.WriteSeqLen(1);
        message.WriteColor(Color.Red);
        message.WriteEntityRef(default);
        message.WriteColor(Color.Blue);
        byte[] expected = message.ToArray();

        var rpc = new PostcardWriter(64);
        rpc.WriteColor(Color.Green);
        rpc.WriteSeqLen(1);
        rpc.WriteAssetId(iconId);
        rpc.WriteEntityRef(default);
        byte[] rpcPayload = rpc.ToArray();

        var context = new AssemblyLoadContext(
            nameof(EngineReferenceTypesTravelThroughTheirRuntimeWireForms),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.RallyCodec", throwOnError: true)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("EncodeSample")!.Invoke(null, null));
            Assert.Equal(Convert.ToHexString(expected), Convert.ToHexString(encoded));
            string icon = iconId.ToString();
            Assert.Equal(
                $"True|True|True|{icon}|{icon},AssetRef<Icon>.Empty|{new Color(1f, 0.5f, 0.25f)}|{Color.Red}|True|"
                    + $"{Color.Blue}",
                codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded })
            );

            Type painterType = assembly.GetType("Game.Painter", throwOnError: true)!;
            var painter = (IGeneratedScriptMethods)Activator.CreateInstance(painterType)!;
            painter.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Painter::Paint"),
                NetworkingIntegrationTests.RpcArguments(rpcPayload)
            );
            Assert.Equal($"{Color.Green}|{icon}|True", painterType.GetField("Received")!.GetValue(painter));
        }
        finally
        {
            context.Unload();
        }
    }
}
