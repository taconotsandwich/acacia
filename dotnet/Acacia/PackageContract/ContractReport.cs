namespace Acacia.PackageContract;

internal sealed record ContractReport(
    bool Finished,
    int Sources,
    int Contexts,
    int References,
    List<Finding> Findings);
