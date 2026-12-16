namespace Acacia.Editor.Diagnostics;

public sealed record PhaseTimings(
    double EarlyUpdateUs,
    double FixedUpdateUs,
    double UpdateUs,
    double LateUpdateUs,
    double PreRenderUs,
    double RenderUs,
    double PostRenderUs,
    ulong FixedUpdateIterations
);
