namespace Acacia.PackageContract;

internal sealed record ContractInput(
    PackageInput[] Packages,
    SourceInput[] Sources,
    GeneratedInput[]? GeneratedTypes = null
);
