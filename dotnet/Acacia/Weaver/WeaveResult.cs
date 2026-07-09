namespace Acacia.Weaver;

/// <summary>Outcome classification for a single weave.</summary>
public enum WeaveOutcome
{
    /// <summary>The assembly was rewritten and written back to disk.</summary>
    Woven,

    /// <summary>
    /// The assembly already carried the weave marker, so it was left untouched
    /// (the idempotent no-op path taken on incremental rebuilds).
    /// </summary>
    AlreadyWoven,
}

/// <summary>Result of a single weave.</summary>
/// <param name="Outcome">What the weaver did.</param>
/// <param name="Version">
/// The marker version now on the assembly (the version just written for
/// <see cref="WeaveOutcome.Woven"/>, or the pre-existing version for
/// <see cref="WeaveOutcome.AlreadyWoven"/>).
/// </param>
/// <param name="AppliedPasses">Names of the passes that reported a modification.</param>
public sealed record WeaveResult(
    WeaveOutcome Outcome,
    int Version,
    IReadOnlyList<string> AppliedPasses);
