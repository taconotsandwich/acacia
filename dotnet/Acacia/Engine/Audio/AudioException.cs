#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>The engine refused an audio call. <see cref="Error"/> says why.</summary>
public sealed class AudioException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public AudioError Error { get; }

    private AudioException(AudioError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// What a native audio call that returned <paramref name="status"/> failed with: an
    /// <see cref="AudioException"/> when the engine refused it with an audio error, else an
    /// <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static InvalidOperationException Failure(string operation, StatusCode status)
    {
        AudioError? error = AudioError.TakeNative();
        return Create(error, NativeErrors.Describe(operation, status));
    }

    /// <summary>
    /// What a native audio call that reports failure through its return value failed with: an
    /// <see cref="AudioException"/> when the engine refused it with an audio error, else an
    /// <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static InvalidOperationException Failure(string operation)
    {
        AudioError? error = AudioError.TakeNative();
        return Create(error, NativeErrors.Describe(operation));
    }

    /// <summary>
    /// The refusal of an argument the Rust twin refuses with <see cref="AudioError.InvalidParameter"/>, in the
    /// words of its message.
    /// </summary>
    internal static AudioException InvalidParameter(string name, string reason) =>
        new(new AudioError.InvalidParameter(name, reason), $"invalid audio parameter {name}: {reason}");

    /// <summary>
    /// The refusal of an argument the Rust twin refuses with <see cref="AudioError.InvalidEvent"/>, in the words of
    /// its message.
    /// </summary>
    internal static AudioException InvalidEvent(string message) =>
        new(new AudioError.InvalidEvent(message), $"invalid audio event: {message}");

    /// <summary>
    /// The refusal of an argument the Rust twin refuses with <see cref="AudioError.InvalidGraph"/>, in the words of
    /// its message.
    /// </summary>
    internal static AudioException InvalidGraph(string message) => new(new AudioError.InvalidGraph(message), message);

    /// <summary>
    /// The refusal of a bus name the Rust twin refuses with <see cref="AudioError.InvalidBus"/>, in the words of its
    /// message.
    /// </summary>
    internal static AudioException InvalidBus(string bus) => new(new AudioError.InvalidBus(bus), $"invalid bus: {bus}");

    // The callers read the error before the message, because taking the message clears it.
    private static InvalidOperationException Create(AudioError? error, string message) =>
        error is null ? new InvalidOperationException(message) : new AudioException(error, message);
}
