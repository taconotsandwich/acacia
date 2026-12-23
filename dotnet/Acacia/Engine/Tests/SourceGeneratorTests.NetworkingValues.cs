using System.Collections.Immutable;
using System.Numerics;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="Guid"/>, <see cref="Color32"/>, the int vectors, <see cref="Rect"/>,
/// <see cref="RectInt"/> and <see cref="Matrix4x4"/> in messages, collections and
/// RPC parameters: generated code writes each through its one runtime wire form
/// (<see cref="NetworkingWireFormTests"/> pins those bytes against Rust).
/// </summary>
public partial class SourceGeneratorTests
{
    private const string ValueNetworking = """
using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;

namespace Game
{
    [NetMessage]
    public struct Survey : INetMessage
    {
        public Guid Id;
        public List<Guid> Ids;
        public Color32 Swatch;
        public Vector2Int Cell;
        public Vector3Int[] Voxels;
        public Rect Area;
        public RectInt? Cells;
        public Matrix4x4 Transform;
    }

    public sealed partial class Surveyor : AcaciaScript
    {
        public string Received = "";

        [ServerRpc]
        private void Mark(Guid id, Color32 swatch, RectInt area) =>
            Received = id + "|" + swatch + "|" + area;
    }

    public static class SurveyCodec
    {
        public static readonly Guid SiteId = Guid.Parse("5f0c1e2d-3b4a-4c5d-8e6f-708192a3b4c5");

        public static byte[] EncodeSample()
        {
            var survey = new Survey
            {
                Id = SiteId,
                Ids = new List<Guid> { Guid.Empty },
                Swatch = new Color32(255, 128, 0, 64),
                Cell = new Vector2Int(-1, 2),
                Voxels = new[] { new Vector3Int(3, -4, 70000) },
                Area = new Rect(0.5f, -1f, 2f, 3f),
                Cells = new RectInt(new Vector2Int(-2, 5), new Vector2Int(3, 4)),
                Transform = Matrix4x4.CreateTranslation(5f, 6f, 7f),
            };
            return Acacia.Engine.Generated.Survey_Net.Encode(in survey);
        }

        public static string Describe(byte[] bytes)
        {
            Survey survey = Acacia.Engine.Generated.Survey_Net.Decode(bytes);
            return string.Join("|",
                survey.Id,
                string.Join(",", survey.Ids),
                survey.Swatch,
                survey.Cell,
                string.Join(",", survey.Voxels),
                survey.Area,
                survey.Cells,
                survey.Transform.Translation);
        }
    }
}
""";

    [Fact]
    public void ValueTypesTravelThroughTheirRuntimeWireForms()
    {
        GeneratorRunResult result = RunNetworkingGenerator(
            ValueNetworking,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
        ulong signature = XxHash3.HashUtf8("acacia.rpc:guid,color32,rectint");
        Assert.Contains($"0x{signature:X16}UL", registration, StringComparison.Ordinal);

        var siteId = Guid.Parse("5f0c1e2d-3b4a-4c5d-8e6f-708192a3b4c5");
        var swatch = new Color32(255, 128, 0, 64);
        var cells = new RectInt(new Vector2Int(-2, 5), new Vector2Int(3, 4));
        var message = new PostcardWriter(160);
        message.WriteGuid(siteId);
        message.WriteSeqLen(1);
        message.WriteGuid(Guid.Empty);
        message.WriteColor32(swatch);
        message.WriteVector2Int(new Vector2Int(-1, 2));
        message.WriteSeqLen(1);
        message.WriteVector3Int(new Vector3Int(3, -4, 70_000));
        message.WriteRect(new Rect(0.5f, -1f, 2f, 3f));
        message.WriteOptionTag(true);
        message.WriteRectInt(cells);
        message.WriteMatrix4x4(Matrix4x4.CreateTranslation(5f, 6f, 7f));
        byte[] expected = message.ToArray();

        var rpc = new PostcardWriter(64);
        rpc.WriteGuid(siteId);
        rpc.WriteColor32(swatch);
        rpc.WriteRectInt(cells);
        byte[] rpcPayload = rpc.ToArray();

        var context = new AssemblyLoadContext(
            nameof(ValueTypesTravelThroughTheirRuntimeWireForms),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type codec = assembly.GetType("Game.SurveyCodec", throwOnError: true)!;
            byte[] encoded = Assert.IsType<byte[]>(codec.GetMethod("EncodeSample")!.Invoke(null, null));
            Assert.Equal(Convert.ToHexString(expected), Convert.ToHexString(encoded));
            Assert.Equal(
                string.Join(
                    "|",
                    siteId,
                    Guid.Empty,
                    swatch,
                    new Vector2Int(-1, 2),
                    new Vector3Int(3, -4, 70_000),
                    new Rect(0.5f, -1f, 2f, 3f),
                    cells,
                    new Vector3(5f, 6f, 7f)
                ),
                codec.GetMethod("Describe")!.Invoke(null, new object[] { encoded })
            );

            Type surveyorType = assembly.GetType("Game.Surveyor", throwOnError: true)!;
            var surveyor = (IGeneratedScriptMethods)Activator.CreateInstance(surveyorType)!;
            surveyor.InvokeScriptMethod(
                XxHash3.HashUtf8("Game::Surveyor::Mark"),
                NetworkingIntegrationTests.RpcArguments(rpcPayload)
            );
            Assert.Equal($"{siteId}|{swatch}|{cells}", surveyorType.GetField("Received")!.GetValue(surveyor));
        }
        finally
        {
            context.Unload();
        }
    }
}
