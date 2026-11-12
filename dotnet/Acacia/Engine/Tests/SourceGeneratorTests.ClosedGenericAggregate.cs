using System.Collections.Immutable;
using System.Reflection;
using System.Runtime.Loader;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A closed generic <c>[Serializable]</c> struct used as a script field. The
/// aggregate check has no generic guard (only script classes are held to the
/// top-level non-generic shape), so this pins what the behaviour generator
/// does with it today: its diagnostics, the compile result of its output, the
/// generated serializer sources and the managed hot-reload round trip.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string ClosedGenericAggregateSource = """
        using System;
        using Acacia.Engine;

        namespace PairGame;

        [Serializable]
        public struct Pair<TA, TB>
        {
            public TA First;
            public TB Second;
        }

        public partial class Holder : AcaciaScript
        {
            public Pair<int, string> Value;
        }
        """;

    [Fact]
    public void ClosedGenericAggregate_GeneratedSourcesAndDiagnostics()
    {
        GeneratorRunResult result = RunBehaviourGenerator(
            ClosedGenericAggregateSource,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics);

        IEnumerable<Diagnostic> compileErrors = output
            .GetDiagnostics(TestContext.Current.CancellationToken)
            .Where(d => d.Severity == DiagnosticSeverity.Error);
        AssertRunSnapshot("ClosedGenericAggregate", result.GeneratedSources.Select(g => g.HintName), diagnostics.Concat(compileErrors));

        foreach (GeneratedSourceResult generated in result.GeneratedSources
                     .Where(g => ClosedGenericAggregateHints.Contains(g.HintName)))
        {
            SerializationFixtures.AssertSnapshot(
                Path.Combine("ClosedGenericAggregate", generated.HintName + ".txt"),
                generated.SourceText.ToString());
        }
    }

    /// <summary>
    /// The aggregate is accepted and flattened into native-backed leaves
    /// (<c>Value.First</c> fixed, <c>Value.Second</c> dynamic), so the managed
    /// hot-reload payload carries no field for it: the round trip writes an
    /// empty record and reading it back leaves the target untouched.
    /// </summary>
    [Fact]
    public void ClosedGenericAggregate_ManagedPayloadRoundTripsAsEmpty()
    {
        RunBehaviourGenerator(ClosedGenericAggregateSource, out Compilation output, out _);

        var context = new AssemblyLoadContext(nameof(ClosedGenericAggregate_ManagedPayloadRoundTripsAsEmpty), isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type holderType = assembly.GetType("PairGame.Holder", throwOnError: true)!;
            FieldInfo valueField = holderType.GetField("Value")!;
            Type serializer = assembly.GetType("Acacia.Engine.GeneratedScriptSerializer", throwOnError: true)!;
            const BindingFlags flags = BindingFlags.NonPublic | BindingFlags.Static;

            object pair = Activator.CreateInstance(valueField.FieldType)!;
            valueField.FieldType.GetField("First")!.SetValue(pair, 7);
            valueField.FieldType.GetField("Second")!.SetValue(pair, "seven");
            var source = (AcaciaScript)Activator.CreateInstance(holderType)!;
            valueField.SetValue(source, pair);

            using var stream = new MemoryStream();
            using (var writer = new BinaryWriter(stream, System.Text.Encoding.UTF8, leaveOpen: true))
                serializer.GetMethod("SerializePayload", flags)!.Invoke(null, new object[] { source, writer });
            byte[] payload = stream.ToArray();
            Assert.Equal(new byte[] { 0, 0, 0, 0 }, payload);

            var target = (AcaciaScript)Activator.CreateInstance(holderType)!;
            using var reader = new BinaryReader(new MemoryStream(payload));
            serializer.GetMethod("DeserializeFields", flags)!.Invoke(null, new object[] { target, reader, reader.ReadInt32() });
            Assert.Equal(payload.Length, reader.BaseStream.Position);
            Assert.Equal(Activator.CreateInstance(valueField.FieldType), valueField.GetValue(target));
        }
        finally
        {
            context.Unload();
        }
    }

    private static readonly string[] ClosedGenericAggregateHints =
    {
        "FieldMetadata.g.cs",
        "GeneratedEcsFieldManifest.g.cs",
        "ScriptFieldAccessors.g.cs",
        "ScriptSerializer.g.cs",
    };
}
