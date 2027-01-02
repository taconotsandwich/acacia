namespace Acacia.Engine.Collections;

/// <summary>
/// Policy for how <see cref="RingBuffer{T}"/> reacts when <c>Push</c> is called on a full buffer.
/// </summary>
public enum OverflowPolicy : byte
{
    /// <summary>Throw <see cref="System.InvalidOperationException"/> when pushing to a full buffer.</summary>
    Error,

    /// <summary>Silently overwrite the oldest element, advancing the front by one.</summary>
    OverwriteOldest,
}
