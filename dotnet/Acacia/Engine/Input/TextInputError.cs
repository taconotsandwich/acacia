namespace Acacia.Engine.Input;

/// <summary>Why a text input session refused a request.</summary>
public enum TextInputError : byte
{
    /// <summary>The candidate area is not finite.</summary>
    NonFiniteArea = 0,

    /// <summary>The session has ended.</summary>
    Ended = 1,
}
