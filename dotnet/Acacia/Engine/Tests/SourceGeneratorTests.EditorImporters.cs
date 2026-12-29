using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void AssetImporter_IsListedWithItsVersionPackageAndExtensions()
    {
        const string source = """
            using Acacia.Editor.Assets;

            namespace Studio
            {
                [AssetImporter("acme.csv-table", Version = int.MaxValue, Extensions = new[] { ".CSV", "tsv" })]
                public sealed class CsvTableImporter : AssetImporter
                {
                    public override void Import(AssetImportContext context) { }
                }

                [AssetImporter("acme.notes", Extensions = new[] { ".note" })]
                internal sealed class NotesImporter : AssetImporter
                {
                    public override void Import(AssetImportContext context) { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        int defaultVersion = new global::Acacia.Editor.Assets.AssetImporterAttribute("acme.notes").Version;
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "importer acme.csv-table 2147483647 editordeclarationfixture csv,tsv Studio.CsvTableImporter",
                    $"importer acme.notes {defaultVersion} editordeclarationfixture note Studio.NotesImporter",
                },
                declared.Entries
            )
        );
    }

    [Fact]
    public void InvalidAssetImporter_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Assets;

            [AssetImporter("acme.plain", Extensions = new[] { "txt2" })]
            public sealed class NotAnImporter { }

            [AssetImporter("acme.abstract", Extensions = new[] { "abs" })]
            public abstract class AbstractImporter : AssetImporter { }

            [AssetImporter("Acme Upper", Extensions = new[] { "up" })]
            public sealed class UpperImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.none")]
            public sealed class NoExtensionImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.dotted", Extensions = new[] { "tar.gz" })]
            public sealed class DottedImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.dot-only", Extensions = new[] { "." })]
            public sealed class DotOnlyImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.double-dot", Extensions = new[] { "..csv" })]
            public sealed class DoubleDotImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.dup-ext", Extensions = new[] { ".CSV", "csv" })]
            public sealed class DuplicateExtensionImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.zero", Version = int.MinValue, Extensions = new[] { "zero" })]
            public sealed class ZeroImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.twice", Extensions = new[] { "one" })]
            public sealed class FirstImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }

            [AssetImporter("acme.twice", Extensions = new[] { "two" })]
            public sealed class SecondImporter : AssetImporter
            {
                public override void Import(AssetImportContext context) { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(10, messages.Length);
        Assert.Contains(messages, message =>
            message.Contains("'NotAnImporter' must derive from Acacia.Editor.Assets.AssetImporter")
        );
        Assert.Contains(messages, message => message.Contains("'AbstractImporter' must not be abstract"));
        Assert.Contains(messages, message => message.Contains("id 'Acme Upper' must be nonempty lowercase"));
        Assert.Contains(messages, message => message.Contains("'acme.none' must own at least one extension"));
        Assert.Contains(messages, message => message.Contains("extension 'tar.gz' must be letters, digits"));
        Assert.Contains(messages, message => message.Contains("extension '.' must be letters, digits"));
        Assert.Contains(messages, message => message.Contains("extension '..csv' must be letters, digits"));
        Assert.Contains(messages, message => message.Contains("declares extension 'csv' more than once"));
        Assert.Contains(messages, message => message.Contains("'acme.zero' version -2147483648 must be non-negative"));
        Assert.Contains(messages, message => message.Contains("id 'acme.twice' is already declared in this assembly"));
    }

    [Fact]
    public void AssetImporter_SettingsSchemaCoversSupportedTypesAndInspectorAttributes()
    {
        const string source = """
            using System;
            using System.Collections.Generic;
            using Acacia.Editor.Assets;
            using Acacia.Engine;

            namespace Studio
            {
                public enum TableMode { Fast, HighQuality }

                [Serializable]
                public struct ColumnRule
                {
                    public string Name;
                    [Range(1, 64)]
                    public int MaxWidth;
                }

                [AssetImporter("acme.rich-csv", Version = 1, Extensions = new[] { ".rcsv" })]
                public sealed class RichCsvImporter : AssetImporter
                {
                    [InspectorName("Trim Cells")]
                    [Tooltip("Remove leading and trailing spaces.")]
                    public bool TrimCells = true;

                    [Range(0.5f, 4.0f)]
                    public float Scale = 1.0f;

                    public TableMode Mode = TableMode.Fast;
                    public List<string> Tags = new();
                    public Dictionary<string, int> Limits = new();
                    public ColumnRule Primary = new() { Name = "id", MaxWidth = 16 };

                    [SerializeField]
                    [HideInInspector]
                    private byte _internalFlags = 1;

                    [NonSerialized]
                    public object? IgnoredRuntimeCache;

                    public override void Import(AssetImportContext context) { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            string schemaLine = Assert.Single(declared.Entries, entry => entry.StartsWith("importerSchema "));
            Assert.Contains("\"key\":\"trim_cells\"", schemaLine);
            Assert.Contains("\"label\":\"Trim Cells\"", schemaLine);
            Assert.Contains("\"tooltip\":\"Remove leading and trailing spaces.\"", schemaLine);
            Assert.Contains(
                "\"key\":\"scale\",\"type\":{\"type\":\"float\",\"minimum\":0.5,\"maximum\":4.0}",
                schemaLine
            );
            Assert.Contains(
                "\"key\":\"mode\",\"type\":{\"type\":\"choice\",\"values\":[\"Fast\",\"HighQuality\"]}",
                schemaLine
            );
            Assert.Contains(
                "\"key\":\"tags\",\"type\":{\"type\":\"array\",\"element\":{\"type\":\"string\"}}",
                schemaLine
            );
            Assert.Contains(
                "\"key\":\"limits\",\"type\":{\"type\":\"map\",\"value\":{\"type\":\"integer\","
                    + "\"minimum\":-2147483648,\"maximum\":2147483647}}",
                schemaLine
            );
            Assert.Contains(
                "\"key\":\"primary\",\"type\":{\"type\":\"object\",\"fields\":{"
                    + "\"max_width\":{\"type\":\"integer\",\"minimum\":1,\"maximum\":64},"
                    + "\"name\":{\"type\":\"string\"}}}",
                schemaLine
            );
            Assert.Contains(
                "\"key\":\"internal_flags\",\"type\":{\"type\":\"integer\",\"minimum\":0,\"maximum\":255},"
                    + "\"hidden\":true",
                schemaLine
            );
            Assert.DoesNotContain("ignored_runtime_cache", schemaLine);
        });
    }

    [Fact]
    public void AssetImporter_UnsupportedFieldTypesAndNoOpAttributesAreCompileErrors()
    {
        const string source = """
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Editor.Assets;
            using Acacia.Engine;

            namespace Studio
            {
                [Flags]
                public enum BadFlags { None = 0, One = 1 }

                public sealed class NotSerializable { public int X; }

                [Serializable]
                public sealed class CyclicNode { public CyclicNode? Next; }

                [Serializable]
                public struct NestedWithTooltip
                {
                    [Tooltip("Cannot show on nested field")]
                    public int Value;
                }

                [Version(1)]
                [AssetImporter("acme.bad-settings", Extensions = new[] { ".bad" })]
                public sealed class BadSettingsImporter : AssetImporter
                {
                    public Vector3 Position;
                    public ulong BigBits;
                    public int? OptionalCount;
                    public BadFlags Flags;
                    public Dictionary<int, string> IntMap = new();
                    public NotSerializable Plain = new();
                    public CyclicNode Cycle = new();
                    public NestedWithTooltip Nested;

                    [Range(0, 10)]
                    public string BadRange = "";

                    [Group("Unsupported")]
                    public int Grouped = 1;

                    [FormerlyNamed("old_name")]
                    public int Renamed = 2;

                    public int SettingsVersion = 0;

                    public override void Import(AssetImportContext context) { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Contains(messages, message => message.Contains("'[Version]' is not supported on asset importer"));
        Assert.Contains(messages, message => message.Contains("'Position' has unsupported type"));
        Assert.Contains(messages, message => message.Contains("'BigBits' has unsupported type"));
        Assert.Contains(messages, message => message.Contains("'OptionalCount' has unsupported type"));
        Assert.Contains(messages, message => message.Contains("[Flags] enum"));
        Assert.Contains(messages, message => message.Contains("importer setting maps must use string keys"));
        Assert.Contains(messages, message => message.Contains("'Plain' has unsupported type"));
        Assert.Contains(messages, message => message.Contains("cyclic type"));
        Assert.Contains(messages, message => message.Contains("[Tooltip] on nested setting field"));
        Assert.Contains(
            messages,
            message => message.Contains("[Range] on setting field 'BadRange' is only supported on numeric")
        );
        Assert.Contains(
            messages,
            message => message.Contains("'[Group]' is not supported on asset importer setting")
        );
        Assert.Contains(
            messages,
            message => message.Contains("'[FormerlyNamed]' is not supported on asset importer setting")
        );
        Assert.Contains(messages, message => message.Contains("reserved key 'settings_version'"));
    }
}
