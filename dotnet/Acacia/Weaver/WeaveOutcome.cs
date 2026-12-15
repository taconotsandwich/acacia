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
