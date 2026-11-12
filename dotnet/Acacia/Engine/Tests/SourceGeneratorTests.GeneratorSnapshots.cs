using System.Collections.Immutable;
using System.Globalization;
using System.Text;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Pins the source every serializer-emitting generator produces today for one
/// fixture covering the main field kinds. A snapshot diff is a generated-code
/// change; regenerate with <c>ACACIA_UPDATE_GENERATOR_SNAPSHOTS=1</c>.
/// Each run also pins its hint names and generator diagnostics in
/// <c>_run.txt</c>, so a field kind that stops (or starts) being accepted shows.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string SnapshotBehaviourSource = """
        using System;
        using System.Collections.Generic;
        using Acacia.Engine;

        namespace SnapshotGame;

        public enum Mood { Calm, Angry = 5 }

        [Serializable]
        public struct Stats
        {
            public int Health;
            public float Speed;
        }

        [Serializable]
        public sealed class Loadout
        {
            public string Name = "";
            public List<int> Slots = new();
        }

        public interface IAbility { }

        [Serializable]
        public sealed class Dash : IAbility
        {
            public float Distance = 2f;
        }

        public partial class Sidekick : AcaciaScript
        {
            public float Loyalty;
        }

        public partial class Hero : AcaciaScript
        {
            public int Level;
            public long Score;
            public float Speed;
            public double Precision;
            public bool Alive;
            public byte Flags;
            public string Title = "";
            public Mood Mood;
            public int[] Scores = Array.Empty<int>();
            public List<string> Tags = new();
            public Dictionary<string, int> Inventory = new();
            public Stats Stats;
            public Loadout Gear = new();
            public AssetRef<TextureAsset> Portrait;
            public Sidekick? Buddy;
            public TextureAsset? Icon;
            [Reference] public IAbility? Ability;
        }
        """;

    [Fact]
    public void GeneratorSnapshot_BehaviourSerializers()
    {
        GeneratorRunResult result = RunBehaviourGenerator(
            SnapshotBehaviourSource,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        AssertRunSnapshot("Behaviour", result.GeneratedSources.Select(g => g.HintName), diagnostics);
        foreach (string hint in new[]
                 {
                     "ScriptSerializer.g.cs",
                     "ScriptFieldAccessors.g.cs",
                     "FieldMetadata.g.cs",
                     "GeneratedEcsFieldManifest.g.cs",
                     "GeneratedBehaviorManifest.g.cs",
                     "GeneratedDescriptorManifest.g.cs",
                     "ReferenceFactoryRegistration.g.cs",
                 })
        {
            string source = Assert.Single(result.GeneratedSources, g => g.HintName == hint)
                .SourceText.ToString();
            SerializationFixtures.AssertSnapshot(Path.Combine("Behaviour", hint + ".txt"), source);
        }
    }

    private const string SnapshotWindowSource = """
        using System;
        using System.Collections.Generic;
        using System.Globalization;
        using System.Linq;
        using Acacia.Editor.Windows;
        using Acacia.Engine.Serialization;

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
                window.Widths = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase) { ["Name"] = 120, ["Type"] = 80 };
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
                string.Join(",", window.Widths.OrderBy(entry => entry.Key, StringComparer.Ordinal).Select(entry => entry.Key + "=" + entry.Value)),
                string.Join(",", window.Open.OrderBy(tab => tab)),
                window.Cursor.Line + "," + window.Cursor.Column.ToString(CultureInfo.InvariantCulture),
                window.Head is null ? "null" : window.Head.Label + ":" + string.Join(",", window.Head.Weights.Select(w => w.ToString(CultureInfo.InvariantCulture))),
                "transient=" + window.Transient,
            });
        }
        """;

    /// <summary>Script fields do not support nullable scalars; the window tree codec does.</summary>
    [Fact]
    public void GeneratorSnapshot_BehaviourNullableScalarDiagnostic()
    {
        GeneratorRunResult result = RunBehaviourGenerator(
            """
            using Acacia.Engine;

            namespace SnapshotGame;

            public partial class Bonus : AcaciaScript
            {
                public int? Value;
            }
            """,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        AssertRunSnapshot("BehaviourNullable", result.GeneratedSources.Select(g => g.HintName), diagnostics);
    }

    [Fact]
    public void GeneratorSnapshot_WindowStateCodec()
    {
        EditorFixture fixture = RunEditorGenerator(SnapshotWindowSource);

        AssertRunSnapshot("WindowCodec", fixture.GeneratedFiles, fixture.Errors);
        SerializationFixtures.AssertSnapshot(
            Path.Combine("WindowCodec", "TreeCodecs.g.cs.txt"),
            GeneratedTree(fixture.Output, "TreeCodecs.g.cs"));
    }

    [Fact]
    public void GeneratorSnapshot_Persistence()
    {
        GeneratorRunResult result = RunPersistenceGenerator(
            """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Persistence;

            namespace SnapshotSaves;

            public enum Difficulty { Easy, Hard = 4 }

            [Serializable]
            public sealed class Stats
            {
                public int Health { get; set; }
                public double Xp { get; set; }
            }

            public sealed class Progress
            {
                public bool HardMode { get; set; }
                public int Lives { get; set; }
                public long Score { get; set; }
                public float Speed { get; set; }
                public double Ratio { get; set; }
                public string Level { get; set; } = "";
                public Difficulty Difficulty { get; set; }
                public int[] Unlocked { get; set; } = Array.Empty<int>();
                public List<string> Notes { get; set; } = new();
                public Stats Stats { get; set; } = new();
            }

            [Options]
            public sealed class AudioOptions
            {
                public float MasterVolume { get; set; } = 1f;
            }

            public static class Boot
            {
                public static void Run() => SaveSystem.Register<Progress>();
            }
            """,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        AssertRunSnapshot("Persistence", result.GeneratedSources.Select(g => g.HintName), diagnostics);
        SerializationFixtures.AssertSnapshot(
            Path.Combine("Persistence", "PersistenceRegistration.g.cs.txt"),
            Assert.Single(result.GeneratedSources, g => g.HintName == "PersistenceRegistration.g.cs")
                .SourceText.ToString());
    }

    [Fact]
    public void GeneratorSnapshot_DataAssets()
    {
        GeneratorRunResult result = RunDataAssetGenerator(
            """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace SnapshotData;

            public enum Element { Fire, Ice = 2 }

            [Serializable]
            public sealed class Upgrade
            {
                public int Cost;
                public string Name = "";
            }

            public sealed class WeaponData : AcaciaData
            {
                public int Damage;
                public long Serial;
                public float Range;
                public double Spread;
                public bool TwoHanded;
                public string Title = "";
                public Element Element;
                public int[] Levels = Array.Empty<int>();
                public List<string> Tags = new();
                public Dictionary<string, int> Costs = new();
                public Upgrade Upgrade = new();
                public AssetRef<TextureAsset> Icon;
            }
            """,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        AssertRunSnapshot("DataAsset", result.GeneratedSources.Select(g => g.HintName), diagnostics);
        foreach (string hint in new[] { "DataRegistration.g.cs", "DataAssetManifest.g.cs" })
        {
            SerializationFixtures.AssertSnapshot(
                Path.Combine("DataAsset", hint + ".txt"),
                Assert.Single(result.GeneratedSources, g => g.HintName == hint).SourceText.ToString());
        }
    }

    [Fact]
    public void GeneratorSnapshot_NetworkingAndInputFrameCodecs()
    {
        const string script = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;
            using Demo;

            namespace Game
            {
                public enum Mood { Calm, Angry = 5 }

                [NetMessage(Channel = ChannelKind.Unreliable)]
                public struct ChatMessage : INetMessage
                {
                    public uint Sequence;
                    public long Stamp;
                    public float Volume;
                    public double Precision;
                    public bool Shout;
                    public string Text;
                    public Mood Mood;
                    public int[] Codes;
                    public List<int> Mentions;
                }

                public sealed partial class Pilot : AcaciaScript
                {
                    [Replicated] public int Health;
                    [Replicated(predict: true, interpolate: true)] public float Position;
                    [Replicated(true)] public List<int> History = new();

                    public PlayerControls.GameplayFrame Last { get; private set; }

                    [ServerRpc(Predict = true)]
                    private void SubmitInput(PlayerControls.GameplayFrame frame) => Last = frame;

                    [ServerRpc]
                    private void Say(string text, int channel) { }
                }
            }
            """;

        Compilation output = RunInputAndNetworkingGenerators(
            script, FixedStepAsset, out ImmutableArray<Diagnostic> diagnostics);

        string[] hints = output.SyntaxTrees
            .Select(tree => Path.GetFileName(tree.FilePath))
            .Where(name => name.EndsWith(".g.cs", StringComparison.Ordinal))
            .ToArray();
        AssertRunSnapshot("NetworkingInput", hints, diagnostics);
        foreach (string hint in new[] { "NetworkRegistration.g.cs", "Demo.PlayerControls.g.cs" })
        {
            SerializationFixtures.AssertSnapshot(
                Path.Combine("NetworkingInput", hint + ".txt"),
                GeneratedTree(output, hint));
        }
    }

    private static string GeneratedTree(Compilation output, string hint) =>
        Assert.Single(output.SyntaxTrees, tree => Path.GetFileName(tree.FilePath) == hint).ToString();

    private static void AssertRunSnapshot(
        string generator,
        IEnumerable<string> hints,
        IEnumerable<Diagnostic> diagnostics)
    {
        var text = new StringBuilder("hints:\n");
        foreach (string hint in hints.Order(StringComparer.Ordinal))
            text.Append("  ").Append(hint).Append('\n');
        text.Append("diagnostics:\n");
        foreach (string line in diagnostics
                     .Select(d => $"{d.Id} {d.Severity}: {d.GetMessage(CultureInfo.InvariantCulture)}")
                     .Order(StringComparer.Ordinal))
            text.Append("  ").Append(line).Append('\n');
        SerializationFixtures.AssertSnapshot(Path.Combine(generator, "_run.txt"), text.ToString());
    }
}
