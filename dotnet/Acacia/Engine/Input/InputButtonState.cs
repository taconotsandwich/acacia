using System.Runtime.InteropServices;

namespace Acacia.Engine.Input;

/// <summary>
/// A button over one fixed step: whether it is held at the step's end, and
/// how often it was pressed and whether it was released since the handler's
/// previous step. Blittable, so a generated frame that holds it stays blittable.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
public readonly struct InputButtonState : IEquatable<InputButtonState>
{
    private const byte PressedFlag = 1;
    private const byte WasPressedFlag = 2;
    private const byte WasReleasedFlag = 4;

    private readonly byte _flags;
    private readonly int _pressCount;

    /// <summary>A button state, for replayed or tested frames.</summary>
    /// <param name="isPressed">Whether the button is held at the end of the step.</param>
    /// <param name="pressCount">
    /// How many presses began during the step; <see cref="WasPressed"/> is true when it is above zero.
    /// </param>
    /// <param name="wasReleased">Whether the button was released during the step.</param>
    public InputButtonState(bool isPressed, int pressCount, bool wasReleased)
    {
        if (pressCount < 0)
            throw new ArgumentOutOfRangeException(nameof(pressCount), pressCount, "Press count must be non-negative.");
        _flags = (byte)((isPressed ? PressedFlag : 0) | (wasReleased ? WasReleasedFlag : 0));
        _pressCount = pressCount;
    }

    /// <summary>A state from a native fixed sample's flags and press count.</summary>
    internal InputButtonState(byte nativeFlags, uint pressCount)
    {
        if (
            (nativeFlags & ~(PressedFlag | WasPressedFlag | WasReleasedFlag)) != 0
            || ((nativeFlags & WasPressedFlag) != 0) != (pressCount > 0)
        )
        {
            throw new InvalidOperationException(
                $"Native fixed input sample has inconsistent button flags {nativeFlags}."
            );
        }
        _flags = (byte)(nativeFlags & (PressedFlag | WasReleasedFlag));
        _pressCount = (int)Math.Min(pressCount, int.MaxValue);
    }

    /// <summary>Whether the button is held at the end of the step.</summary>
    public bool IsPressed => (_flags & PressedFlag) != 0;

    /// <summary>Whether at least one press began during the step.</summary>
    public bool WasPressed => _pressCount > 0;

    /// <summary>Whether the button was released during the step, including by its map being blocked.</summary>
    public bool WasReleased => (_flags & WasReleasedFlag) != 0;

    /// <summary>How many presses began during the step.</summary>
    public int PressCount => _pressCount;

    public bool Equals(InputButtonState other) => _flags == other._flags && _pressCount == other._pressCount;

    public override bool Equals(object? obj) => obj is InputButtonState other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_flags, _pressCount);

    public static bool operator ==(InputButtonState left, InputButtonState right) => left.Equals(right);

    public static bool operator !=(InputButtonState left, InputButtonState right) => !left.Equals(right);

    public override string ToString() =>
        $"InputButtonState(IsPressed: {IsPressed}, PressCount: {PressCount}, WasReleased: {WasReleased})";
}
