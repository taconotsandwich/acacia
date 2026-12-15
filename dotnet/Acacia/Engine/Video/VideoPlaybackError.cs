#nullable enable

namespace Acacia.Engine.Video;

/// <summary>Why one video surface stopped playing.</summary>
public readonly struct VideoPlaybackError
{
    internal VideoPlaybackError(
        VideoErrorCategory category,
        VideoBackend backend,
        bool isRetryable,
        string message)
    {
        Category = category;
        Backend = backend;
        IsRetryable = isRetryable;
        Message = message;
    }

    /// <summary>
    /// What kind of failure this is. Branch on this rather than on
    /// <see cref="Message"/>, whose wording is not part of the contract.
    /// </summary>
    public VideoErrorCategory Category { get; }

    /// <summary>
    /// Which decode backend produced the failure, or
    /// <see cref="VideoBackend.Unknown"/> when it happened before one was
    /// chosen -- a clip that never loaded has no backend.
    /// </summary>
    public VideoBackend Backend { get; }

    /// <summary>
    /// Whether asking again could plausibly succeed with nothing else changing.
    /// Answered natively so this side never has to keep its own copy of which
    /// categories are worth retrying.
    /// </summary>
    public bool IsRetryable { get; }

    /// <summary>Diagnostic text. Empty when the source carried none.</summary>
    public string Message { get; }
}
