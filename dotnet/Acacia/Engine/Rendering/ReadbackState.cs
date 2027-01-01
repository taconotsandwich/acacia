#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>What polling a native readback answered: 0 pending, 1 done, 2 failed with an error code.</summary>
internal readonly record struct ReadbackState(byte Status, byte ErrorCode)
{
    internal bool Done => Status == 1;

    internal ReadbackError? Error => Status == 2 ? (ReadbackError)ErrorCode : null;

    /// <summary>Throw unless <paramref name="what"/>, which was polled, is done.</summary>
    internal void RequireDone(string what)
    {
        if (Error is { } error)
            throw new ReadbackException(error, $"The {what} failed: {error}.");
        if (!Done)
            throw new ReadbackException(ReadbackError.NotReady, $"The {what} is not done yet.");
    }
}
