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
                    "importer acme.csv-table 2147483647 editordeclarationfixture csv,tsv Source Studio."
                        + "CsvTableImporter",
                    $"importer acme.notes {defaultVersion} editordeclarationfixture note Source Studio.NotesImporter",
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
}
