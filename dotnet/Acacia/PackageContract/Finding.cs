namespace Acacia.PackageContract;

internal sealed record Finding(
    string Kind,
    string Path,
    int Line,
    string Reference,
    string[] Packages,
    string[] Defines
);
