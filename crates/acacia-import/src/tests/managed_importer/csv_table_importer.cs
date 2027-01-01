using Acacia.Editor.Assets;

namespace Fixture.Import;

/// <summary>
/// Counts a CSV table's rows into the main asset and keeps its header line as
/// the <c>header</c> sub-asset. <c>FixtureVersion.Value</c> comes from a file
/// the test writes beside this one, so one source builds every version.
/// </summary>
[AssetImporter("acme.csv-table", Version = FixtureVersion.Value, Extensions = new[] { ".csv" })]
public sealed class CsvTableImporter : AssetImporter
{
    protected override void Import(AssetImportContext context)
    {
        // Console output must not reach the worker's protocol stream.
        Console.WriteLine($"importing {context.SourcePath}");
        var lines = File.ReadAllLines(context.SourcePath);
        context.SetMain($"rows={lines.Length - 1} version={FixtureVersion.Value}");
        context.Add("header", lines[0]);
    }
}
