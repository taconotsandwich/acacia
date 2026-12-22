using System.ComponentModel;
using Acacia.Engine.Networking;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Writes a message into <paramref name="destination"/> and returns the number of bytes written.
/// Generated code passes one to <see cref="NetTypeRegistry"/> for each <c>[NetMessage]</c> struct.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public delegate int EncodeDelegate<T>(in T value, Span<byte> destination)
    where T : struct, INetMessage;
