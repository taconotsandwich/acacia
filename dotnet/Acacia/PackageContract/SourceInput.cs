namespace Acacia.PackageContract;

internal sealed record SourceInput(string Path, string[][] Requirements, bool EditorOnly = false);
