namespace Acacia.Engine.Animation;

/// <summary>An animator refused to play a state or a montage.</summary>
public sealed class AnimationPlayException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public AnimationPlayError Error { get; }

    internal AnimationPlayException(AnimationPlayError error, string message)
        : base(message) => Error = error;
}
