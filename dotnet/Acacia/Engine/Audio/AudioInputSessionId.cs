namespace Acacia.Engine.Audio;

/// <summary>A capture session, as the input events name it.</summary>
public readonly record struct AudioInputSessionId
{
    internal AudioInputSessionId(ulong value) => Value = value;

    internal ulong Value { get; }
}
