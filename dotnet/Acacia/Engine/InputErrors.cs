using Acacia.Engine.Input;

namespace Acacia.Engine;

/// <summary>Turns a refused native input call into the exception of the error the input system reported.</summary>
internal static class InputErrors
{
    internal static void ThrowIfFailed(string message, StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw LastFailure(message, status);
    }

    /// <summary>The exception for the last refused call, which reading clears.</summary>
    internal static InvalidOperationException LastFailure(string message, StatusCode? status = null)
    {
        uint failure = NativeMethods.acacia_input_last_error();
        string text = status is { } code ? NativeErrors.Describe(message, code) : NativeErrors.Describe(message);
        byte error = (byte)failure;
        return (failure >> 8) switch
        {
            1 => new InputUserException((InputUserError)error, text),
            2 => new BindingException((BindingError)error, text),
            3 => new InputContextException((InputContextError)error, text),
            4 => new InputRumbleException((InputRumbleError)error, text),
            5 => new TextInputException((TextInputError)error, text),
            _ => new InvalidOperationException(text),
        };
    }
}
