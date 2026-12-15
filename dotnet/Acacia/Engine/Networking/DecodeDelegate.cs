namespace Acacia.Engine.Networking;

public delegate bool DecodeDelegate<T>(ReadOnlySpan<byte> payload, out T value)
    where T : struct, INetMessage;
