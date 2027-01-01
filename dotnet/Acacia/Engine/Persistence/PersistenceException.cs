using Acacia.Engine.Serialization;

namespace Acacia.Engine.Persistence;

/// <summary>A save or options call failed. <see cref="Error"/> says why.</summary>
public sealed class PersistenceException : InvalidOperationException
{
    private const byte NoError = byte.MaxValue;

    internal PersistenceException(PersistenceError error, string message, Exception? innerException = null)
        : base(message, innerException) => Error = error;

    /// <summary>Why the call failed.</summary>
    public PersistenceError Error { get; }

    /// <summary>
    /// What a native persistence call that returned <paramref name="status"/> failed with: a
    /// <see cref="PersistenceException"/> when the store refused it, else an
    /// <see cref="InvalidOperationException"/>.
    /// </summary>
    internal static InvalidOperationException Failure(string operation, StatusCode status)
    {
        byte error = NativeMethods.acacia_persistence_last_error();
        return Create(error, NativeErrors.Describe(operation, status));
    }

    /// <summary>
    /// What a native persistence call that reports failure through its return value failed with, as
    /// <see cref="Failure(string, StatusCode)"/> gives it.
    /// </summary>
    internal static InvalidOperationException Failure(string operation)
    {
        byte error = NativeMethods.acacia_persistence_last_error();
        return Create(error, NativeErrors.Describe(operation));
    }

    /// <summary>A stored value that <paramref name="error"/> says does not fit its type.</summary>
    internal static PersistenceException Serialization(TreeValueException error) =>
        new(PersistenceError.Serialization, error.Message, error);

    /// <summary>What the store handed back does not read as the data it should be.</summary>
    internal static PersistenceException InvalidData(string message, Exception? innerException = null) =>
        new(PersistenceError.InvalidData, message, innerException);

    // The callers read the error before the message, because taking the message clears it.
    private static InvalidOperationException Create(byte error, string message) =>
        error == NoError
            ? new InvalidOperationException(message)
            : new PersistenceException((PersistenceError)error, message);
}
