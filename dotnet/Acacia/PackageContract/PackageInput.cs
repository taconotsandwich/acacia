namespace Acacia.PackageContract;

internal sealed record PackageInput(string Id, string Define, bool Required, string[] Requires);
