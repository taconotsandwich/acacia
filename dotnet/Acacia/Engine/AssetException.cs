namespace Acacia.Engine;

/// <summary><see cref="Assets"/> or an <see cref="AssetHandle{T}"/> refused a call.</summary>
public sealed class AssetException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public AssetError Error { get; }

    internal AssetException(AssetError error, string message)
        : base(message) => Error = error;

    /// <summary>
    /// What a native asset call failed with, as an <see cref="AssetException"/> when it names its reason.
    /// </summary>
    internal static InvalidOperationException Failure(string message, StatusCode? status = null)
    {
        (RefusalKind Kind, byte Error)? refusal = NativeErrors.TakeRefusal();
        string text = status is { } failed ? NativeErrors.Describe(message, failed) : NativeErrors.Describe(message);
        return refusal is { Kind: RefusalKind.Asset } refused
            ? new AssetException((AssetError)refused.Error, text)
            : new InvalidOperationException(text);
    }
}
