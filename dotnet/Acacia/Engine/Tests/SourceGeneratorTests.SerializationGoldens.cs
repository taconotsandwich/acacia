using System.Collections.Immutable;
using System.Numerics;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;
using Acacia.Shared;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Golden bytes for the codecs a generator emits into the user assembly: the
/// editor window state tree codec (<c>testdata/serialization/window_state/</c>)
/// and the input frame RPC codec (<c>testdata/serialization/input/</c>). Both
/// fixtures are authored here; regenerate with
/// <c>ACACIA_UPDATE_SERIALIZATION_FIXTURES=1</c>.
/// </summary>
public partial class SourceGeneratorTests
{
    private const BindingFlags AnyStatic = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;

    // What InspectorPins.Load prints for a fresh window read from the fixture.
    private const string RestoredInspector =
        "-12|Inspécteur 世|Assets|7|0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0|3,1,2|b,a|"
        + "ignore-case|Name=120,Type=80|Scene,Assets|4,2.5|root:0.5,-1.25|transient=0";

    [Fact]
    public void SerializationGolden_WindowStateEncodesToItsFixture()
    {
        EditorFixture fixture = RunEditorGenerator(SnapshotWindowSource);
        Assert.Empty(fixture.Errors);

        fixture.Run(declared =>
        {
            Type pins = declared.Fixture.GetType("SnapshotEditor.InspectorPins", throwOnError: true)!;
            byte[] saved = (byte[])pins.GetMethod("Save", AnyStatic)!.Invoke(null, null)!;

            byte[] bytes = SerializationFixtures.AssertBytes("window_state/inspector.aval", saved);

            // One key per stored field, by name; the [NonSerialized] field has none.
            Dictionary<string, object> table = BinaryValueReader.DecodeTable(bytes);
            Assert.Equal(11, table.Count);
            Assert.DoesNotContain("Transient", table.Keys);
        });
    }

    [Fact]
    public void SerializationGolden_WindowStateFixtureDecodesIntoAFreshWindow()
    {
        EditorFixture fixture = RunEditorGenerator(SnapshotWindowSource);
        Assert.Empty(fixture.Errors);

        fixture.Run(declared =>
        {
            Type pins = declared.Fixture.GetType("SnapshotEditor.InspectorPins", throwOnError: true)!;
            object restored = pins.GetMethod("Load", AnyStatic)!
                .Invoke(null, new object[] { SerializationFixtures.Read("window_state/inspector.aval") })!;

            Assert.Equal(RestoredInspector, (string)restored);
        });
    }

    /// <summary>
    /// The generated <c>GameplayFrame</c> RPC codec: tick, then the frame's
    /// members by name. The decode side goes through the generated server RPC
    /// dispatch, as a received frame does.
    /// </summary>
    [Fact]
    public void SerializationGolden_GameplayFrameRoundTripsThroughItsFixture()
    {
        Compilation output = RunInputAndNetworkingGenerators(
            FrameRpcScript,
            FixedStepAsset,
            out ImmutableArray<Diagnostic> diagnostics
        );
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext(
            nameof(SerializationGolden_GameplayFrameRoundTripsThroughItsFixture),
            isCollectible: true
        );
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type frameType = assembly.GetType("Demo.PlayerControls+GameplayFrame", throwOnError: true)!;
            object frame = Activator.CreateInstance(
                frameType,
                300u,
                new InputButtonState(false, 0, false),
                new InputButtonState(true, 2, true),
                new Vector2(1f, -0.5f),
                0.25f
            )!;
            MethodInfo echo = assembly.GetType("Game.FrameEcho", throwOnError: true)!.GetMethod("Write")!;

            byte[] bytes = SerializationFixtures.AssertBytes(
                "input/gameplay_frame.bin",
                (byte[])echo.Invoke(null, new[] { frame })!
            );

            Type pilotType = assembly.GetType("Game.Pilot", throwOnError: true)!;
            var pilot = (IGeneratedScriptMethods)Activator.CreateInstance(pilotType)!;
            pilot.InvokeScriptMethod(XxHash3.HashUtf8(FrameRpcPath), NetworkingIntegrationTests.RpcArguments(bytes));
            Assert.Equal(frame, pilotType.GetProperty("Last")!.GetValue(pilot));
        }
        finally
        {
            context.Unload();
        }
    }

    private const string SnapshotWindowSource = """
        using System;
        using System.Collections.Generic;
        using System.Globalization;
        using System.Linq;
        using Acacia.Editor.Windows;
        using Acacia.Engine.CompilerServices;

        namespace SnapshotEditor;

        public enum Tab { Scene, Assets = 3 }

        [Serializable]
        public struct Cursor
        {
            public int Line;
            public float Column;
        }

        [Serializable]
        public sealed class Node
        {
            public string Label = "";
            public List<double> Weights = new();
        }

        public sealed class Inspector : EditorWindow
        {
            public int Count;
            public string Title = "";
            public Tab Tab;
            public int? Pinned;
            public Guid Selection;
            public int[] Recent = Array.Empty<int>();
            public List<string> History = new();
            public Dictionary<string, int> Widths = new(StringComparer.OrdinalIgnoreCase);
            public HashSet<Tab> Open = new();
            public Cursor Cursor;
            public Node? Head;
            [NonSerialized] public int Transient;
        }

        public static class InspectorPins
        {
            public static void Fill(Inspector window)
            {
                window.Count = -12;
                window.Title = "Insp\u00e9cteur \u4e16";
                window.Tab = Tab.Assets;
                window.Pinned = 7;
                window.Selection = new Guid("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0");
                window.Recent = new[] { 3, 1, 2 };
                window.History = new List<string> { "b", "a" };
                window.Widths = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase)
                {
                    ["Name"] = 120,
                    ["Type"] = 80,
                };
                window.Open = new HashSet<Tab> { Tab.Scene, Tab.Assets };
                window.Cursor = new Cursor { Line = 4, Column = 2.5f };
                window.Head = new Node { Label = "root", Weights = new List<double> { 0.5, -1.25 } };
                window.Transient = 99;
            }

            public static byte[] Save()
            {
                var window = new Inspector();
                Fill(window);
                return TreeSerializer.Write(window);
            }

            public static string Load(byte[] bytes)
            {
                var window = new Inspector();
                TreeSerializer.ReadInto(ref window, bytes, TreeLoadMode.Strict);
                return Describe(window);
            }

            public static string Describe(Inspector window) => string.Join("|", new[]
            {
                window.Count.ToString(CultureInfo.InvariantCulture),
                window.Title,
                window.Tab.ToString(),
                window.Pinned?.ToString(CultureInfo.InvariantCulture) ?? "null",
                window.Selection.ToString(),
                string.Join(",", window.Recent),
                string.Join(",", window.History),
                ReferenceEquals(window.Widths.Comparer, StringComparer.OrdinalIgnoreCase) ? "ignore-case" : "ordinal",
                string.Join(",", window.Widths.OrderBy(entry => entry.Key, StringComparer.Ordinal)
                    .Select(entry => entry.Key + "=" + entry.Value)),
                string.Join(",", window.Open.OrderBy(tab => tab)),
                window.Cursor.Line + "," + window.Cursor.Column.ToString(CultureInfo.InvariantCulture),
                window.Head is null
                    ? "null"
                    : window.Head.Label + ":" + string.Join(
                        ",", window.Head.Weights.Select(w => w.ToString(CultureInfo.InvariantCulture))),
                "transient=" + window.Transient,
            });
        }
        """;
}
