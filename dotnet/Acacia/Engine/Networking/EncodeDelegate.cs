namespace Acacia.Engine.Networking;

public delegate int EncodeDelegate<T>(in T value, Span<byte> destination)
    where T : struct, INetMessage;
