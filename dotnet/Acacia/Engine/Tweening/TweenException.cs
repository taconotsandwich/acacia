namespace Acacia.Engine.Tweening;

public enum TweenError : byte
{
    InvalidTime = (byte)FfiTweenError.InvalidTime,
    InvalidValue = (byte)FfiTweenError.InvalidValue,
    TypeMismatch = (byte)FfiTweenError.TypeMismatch,
    InvalidComposition = (byte)FfiTweenError.InvalidComposition,
    MissingBinding = (byte)FfiTweenError.MissingBinding,
    CapacityExceeded = (byte)FfiTweenError.CapacityExceeded,
    InvalidHandle = (byte)FfiTweenError.InvalidHandle,
    ConflictingTarget = (byte)FfiTweenError.ConflictingTarget,
    SessionResetInProgress = (byte)FfiTweenError.SessionResetInProgress,
    InitializationMismatch = (byte)FfiTweenError.InitializationMismatch,
}

public sealed class TweenException : Exception
{
    public TweenError Error { get; }
    public TweenException(TweenError error, string? message = null)
        : base(message ?? error.ToString()) => Error = error;
}

internal static class TweenErrors
{
    internal static TweenException Create(TweenError error, params object?[] details) =>
        new(error, string.Join(" ", details));

    internal static void RequireName(string? value)
    {
        if (string.IsNullOrWhiteSpace(value)) throw new TweenException(TweenError.MissingBinding, "A binding name is required.");
    }

    internal static void RequireEnum<T>(T value, string name) where T : struct, Enum
    {
        try { EnumGuards.ThrowIfUndefined(value, name); }
        catch (ArgumentOutOfRangeException error) { throw new TweenException(TweenError.InvalidValue, error.Message); }
    }
}
