#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>The engine refused an audio call. <see cref="Error"/> says why.</summary>
public sealed class AudioException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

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
        byte error = NativeMethods.acacia_audio_last_error();
        return Create(error, NativeErrors.Describe(operation, status));
    }

    /// <summary>
    /// What a native audio call that reports failure through its return value failed with: an
    /// <see cref="AudioException"/> when the engine refused it with an audio error, else an
    /// <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static InvalidOperationException Failure(string operation)
    {
        byte error = NativeMethods.acacia_audio_last_error();
        return Create(error, NativeErrors.Describe(operation));
    }

    // The callers read the error before the message, because taking the message clears it.
    private static InvalidOperationException Create(byte error, string message) =>
        error == NoError ? new InvalidOperationException(message) : new AudioException((AudioError)error, message);
}
