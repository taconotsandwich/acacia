using System.ComponentModel;
using Acacia.Engine.Networking;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Reads a message from <paramref name="payload"/> and returns whether the bytes held one.
/// Generated code passes one to <see cref="NetTypeRegistry"/> for each <c>[NetMessage]</c> struct.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public delegate bool DecodeDelegate<T>(ReadOnlySpan<byte> payload, out T value)
    where T : struct, INetMessage;
