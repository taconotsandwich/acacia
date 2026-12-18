using System.Collections.Immutable;
using System.Globalization;
using System.Text.RegularExpressions;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The value-tree codec generator emits one write and one read per <c>[Serializable]</c> type,
/// data asset and closed generic its fields reach, and leaves out a type it cannot store.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string CompilerServicesPattern = @"global::Acacia\.Engine\.CompilerServices\.";

    private const string TreeCodecSource = """
        using System;
        using System.Collections.Generic;
        using Acacia.Engine;
        using Acacia.Engine.Rendering;

        namespace SnapshotTree;

        public enum Element { Fire, [FormerlyNamed("Frost")] Ice = 2 }

        public interface IEffect { }

        [Serializable]
        public sealed class Burn : IEffect
        {
            public float Rate = 1f;
            [Reference] public IEffect? Next;
        }

        [Serializable, FormerlyNamed("SnapshotTree.Chill"), Version(3)]
        public sealed class Freeze : IEffect
        {
            public int Turns;
        }

        [Serializable, Version(2)]
        public sealed class Wizard : IUpgradable
        {
            public int Level;

            void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
            {
                if (fromVersion < 2 && stored.TryGet("Rank", out int rank))
                    Level = rank;
                if (stored.TryGet("Titles", out List<string>? titles))
                    Level += titles!.Count;
            }
        }

        [Serializable]
        public struct Range<T>
        {
            public T Min;
            public T Max;
            [SerializeField] private T step;
        }

        [Serializable]
        public struct Stats : ISerializationCallbacks
        {
            public int Health;
            public float? Shield;

            public void OnAfterLoad() => Health = Math.Max(Health, 1);
        }

        [Serializable]
        public sealed class Upgrade
        {
            [SerializeField] private int cost;
            public string Name = "";
            public Element Element;
            public Range<int> Levels;
        }

        public sealed class WeaponData : AcaciaDataAsset
        {
            [FormerlyNamed("Power")] public int Damage;
            public string @class = "";
            public Upgrade[] Upgrades = Array.Empty<Upgrade>();
            public List<Stats> History = new();
            public HashSet<Element> Elements = new();
            public Dictionary<string, int> Costs = new();
            public Dictionary<Element, Upgrade> ByElement = new();
            public AssetRef<TextureAsset> Icon;
            [Reference] public IEffect? Effect;
            [Reference] public List<IEffect> Effects = new();
        }

        [Serializable]
        public sealed class Opaque
        {
            public object Anything = new();
        }
        """;

    [Fact]
    public void GeneratorSnapshot_TreeCodecs()
    {
        GeneratorRunResult result = RunTreeCodecGenerator(
            TreeCodecSource,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        AssertRunSnapshot("TreeCodecs", result.GeneratedSources.Select(g => g.HintName), diagnostics);
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        SerializationFixtures.AssertSnapshot(Path.Combine("TreeCodecs", "TreeCodecs.g.cs.txt"), source);
    }

    [Fact]
    public void TreeCodecs_StoreEachFieldUnderItsNameInSnakeCaseWithoutALeadingUnderscore()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace KeyTree;

            [Serializable]
            public sealed class Keys
            {
                public int level;
                public int MaxHealth;
                public float MaxHP;
                public string HTTPServer = "";
                [SerializeField] private bool _hidden;
                [SerializeField] private int _sampleCount;
                [FormerlyNamed("_oldPower")] public int Damage;
            }
            """;

        GeneratorRunResult result = RunTreeCodecGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string generated = Assert.Single(result.GeneratedSources).SourceText.ToString();
        string[] keys = ["level", "max_health", "max_hp", "http_server", "hidden", "sample_count", "damage"];
        foreach (string key in keys)
        {
            Assert.Contains($"t.Add(\"{key}\", ", generated, StringComparison.Ordinal);
            Assert.Contains($"table.TryGetValue(\"{key}\", out v)", generated, StringComparison.Ordinal);
        }
        Assert.Contains(
            "table.TryGetValue(\"damage\", out v) || table.TryGetValue(\"old_power\", out v))",
            generated,
            StringComparison.Ordinal
        );
        foreach (string name in new[] { "MaxHealth", "MaxHP", "HTTPServer", "OldPower", "_hidden", "_sampleCount" })
            Assert.DoesNotContain($"t.Add(\"{name}\"", generated, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("_level", "level")]
    [InlineData("Level", "_level")]
    public void TreeCodecs_RefuseTwoFieldsThatShareAKey(string first, string second)
    {
        GeneratorRunResult result = RunTreeCodecGenerator(
            "using System; using Acacia.Engine; namespace Dup; [Serializable] public sealed class Twin { "
                + $"[SerializeField] private int {first}; [SerializeField] private int {second}; }}",
            out _,
            out _
        );

        Assert.DoesNotContain(result.GeneratedSources, source =>
            source.SourceText.ToString().Contains("Register<global::Dup.Twin>", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void TreeCodecs_LeaveOutATypeWithAFieldTheyCannotStore()
    {
        GeneratorRunResult result = RunTreeCodecGenerator(TreeCodecSource, out _, out _);

        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.DoesNotContain("SnapshotTree.Opaque", source, StringComparison.Ordinal);
        Assert.Contains("TreeSerializer.Register<global::SnapshotTree.Range<int>>", source, StringComparison.Ordinal);
    }

    /// <summary>
    /// The Weaver turns a woven list, set or dictionary field into a live view that may only be
    /// handed on as an interface it implements, and a woven array on a <c>[Reference]</c>
    /// implementer into a snapshot it hands on as <c>IReadOnlyList&lt;T&gt;</c>. So the helpers
    /// take collections and arrays as read-only interfaces, keep a plain field's comparer by a
    /// type test, and return a new collection or array.
    /// A view over a null field is itself not null, so every collection helper asks
    /// <c>TreeWriter.IsNull</c> first.
    /// </summary>
    [Fact]
    public void TreeCodecs_TakeCollectionsAsInterfacesALiveViewImplements()
    {
        GeneratorRunResult result = RunTreeCodecGenerator(
            """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace Woven;

            public interface IAbility { }

            [Serializable]
            public sealed class Ability : IAbility
            {
                public List<int> Levels = new();
                public HashSet<string> Tags = new();
                public Dictionary<string, int> Scores = new();
                public int[] Steps = Array.Empty<int>();
                [Reference] public HashSet<IAbility>? Peers;
            }
            """,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        const string generic = "global::System.Collections.Generic.";
        foreach (
            string parameter in new[]
            {
                "IReadOnlyList<int>",
                "IReadOnlySet<string>",
                "IReadOnlyDictionary<string, int>",
                "IReadOnlySet<global::Woven.IAbility>",
            }
        )
            Assert.Matches(
                $@"private static object WV_\d+\({Regex.Escape(parameter)} value, "
                    + CompilerServicesPattern
                    + @"TreeWriter w\)",
                source
            );
        Assert.Equal(
            2,
            Regex
                .Matches(
                    source,
                    @"private static object WV_\d+\(IReadOnlyList<int> value, "
                        + CompilerServicesPattern
                        + @"TreeWriter w\)"
                )
                .Count
        );
        Assert.DoesNotMatch(@"WV_\d+\(int\[\] value", source);
        Assert.Matches(
            $@"private static {Regex.Escape(generic)}List<int> RV_\d+\(object v, "
                + CompilerServicesPattern
                + @"TreeReader r\)",
            source
        );
        Assert.Matches(
            @"private static int\[\] RV_\d+\(object v, " + CompilerServicesPattern + @"TreeReader r\)",
            source
        );
        Assert.Matches(
            $@"private static {Regex.Escape(generic)}HashSet<string> "
                + @"RV_\d+\(object v, IReadOnlySet<string> current, "
                + CompilerServicesPattern
                + @"TreeReader r\)",
            source
        );
        Assert.Matches(
            $@"private static {Regex.Escape(generic)}Dictionary<string, int> "
                + @"RV_\d+\(object v, IReadOnlyDictionary<string, int> current, "
                + CompilerServicesPattern
                + @"TreeReader r\)",
            source
        );
        Assert.Contains(
            $"var result = current is {generic}HashSet<string> existing ? new {generic}HashSet<string>(existing."
                + $"Comparer) : new {generic}HashSet<string>();",
            source,
            StringComparison.Ordinal
        );
        Assert.Contains(
            $"var result = current is {generic}Dictionary<string, int> existing ? new {generic}Dictionary<string, "
                + $"int>(table.Count, existing.Comparer) : new {generic}Dictionary<string, int>(table.Count);",
            source,
            StringComparison.Ordinal
        );
        Assert.DoesNotMatch($@"(WV_\d+\(|RV_\d+\(object v, ){Regex.Escape(generic)}", source);
        Assert.Equal(
            5,
            Regex
                .Matches(
                    source,
                    @"WV_\d+\(IReadOnly\w+<[^)]*> value, "
                        + CompilerServicesPattern
                        + @"TreeWriter w\)\s*\{\s*"
                        + @"if \("
                        + CompilerServicesPattern
                        + @"TreeWriter\.IsNull\(value\)\)\s*return "
                        + CompilerServicesPattern
                        + @"TreeWriter\.Null\(\);"
                )
                .Count
        );
    }

    [Theory]
    [InlineData("[Serializable, Version(-1)] public sealed class Stat { public int value; }", "Stat", "a value tree")]
    [InlineData(
        "[Version(-2)] public sealed class Weapon : AcaciaDataAsset { public int Level; }",
        "Weapon",
        "a data asset"
    )]
    public void TreeCodecs_AVersionBelowOneIsAnErrorAtTheType(string declaration, string type, string storage)
    {
        string source = $$"""
            using System;
            using Acacia.Engine;

            namespace Game
            {
                {{declaration}}
            }
            """;

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal(("ACASER005", DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(
            $"'Game.{type}' cannot be stored as {storage}: the type's [Version] must be non-negative",
            error.GetMessage(CultureInfo.InvariantCulture)
        );
        Assert.Equal(type, LocationText(error));
    }

    [Fact]
    public void TreeCodecs_AForeignTypeStoresItsPublicFieldsOnly()
    {
        GeneratorRunResult result = RunGeneratorWithLibrary(
            new TreeCodecGenerator(),
            """
            using System;
            using Acacia.Engine;

            namespace ExternalLib;

            [Serializable]
            public sealed class Foreign
            {
                public int Shown;
                [SerializeField] private int hidden;
                internal int Internal;
            }
            """,
            """
            using System;

            namespace Consumer;

            [Serializable]
            public sealed class Local
            {
                public ExternalLib.Foreign Foreign = new();
            }
            """,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains(
            "TreeSerializer.Register<global::ExternalLib.Foreign>(W_1, static (ref global::ExternalLib.Foreign value, "
                + "Dictionary<string, object> table, global::Acacia.Engine.CompilerServices.TreeReader r)"
                + " => R_1(ref value, table, r, 0), "
                + "static () => new global::ExternalLib.Foreign(), owned: false);",
            source,
            StringComparison.Ordinal
        );
        Assert.Contains("private static readonly string[] K_1 = { \"shown\" };", source, StringComparison.Ordinal);
    }

    /// <summary>
    /// A <c>[Reference]</c> field in a value tree accepts the same implementations the native
    /// reference storage does, those from a referenced assembly included, and writes each of
    /// those by its public fields, as the storage stores them.
    /// </summary>
    [Fact]
    public void TreeCodecs_AReferenceFieldTakesImplementationsFromAnotherAssembly()
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "LibraryConsumer",
            new[]
            {
                CSharpSyntaxTree.ParseText(
                    """
                    using System;
                    using Acacia.Engine;

                    namespace Game;

                    [Serializable]
                    public sealed class Parry : Library.IAbility { public int Window; }

                    [Serializable]
                    public sealed class Loadout
                    {
                        [Reference] public Library.IAbility? Ability;
                    }
                    """,
                    cancellationToken: TestContext.Current.CancellationToken
                ),
            },
            PlatformReferences().Append(CompileLibraryImage("AbilityLibrary", AbilityLibrary)),
            new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                nullableContextOptions: NullableContextOptions.Enable
            )
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(new[] { new TreeCodecGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics,
            TestContext.Current.CancellationToken
        );

        AssertNoErrors(diagnostics, output);
        string source = Assert
            .Single(Assert.Single(driver.GetRunResult().Results).GeneratedSources)
            .SourceText.ToString();
        foreach (string implementer in new[] { "Game.Parry", "Library.Heavy", "Library.Silent", "Library.Slash" })
            Assert.Contains($"TreeSerializer.Register<global::{implementer}>(", source, StringComparison.Ordinal);
        Assert.DoesNotContain("Secret", source, StringComparison.Ordinal);
        Assert.DoesNotContain("Cache", source, StringComparison.Ordinal);
    }
}
