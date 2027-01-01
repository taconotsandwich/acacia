namespace Acacia.Engine.Networking;

/// <summary>
/// The status numbers of the networking C ABI: <c>net_status</c> in <c>crates/acacia-net-ffi/src/lib.rs</c>. A game
/// reads <see cref="NetError"/> instead.
/// </summary>
internal enum NetStatusCode : uint
{
    Ok = 0,
    IO = 100,
    Codec = 101,
    Backpressure = 102,
    NotConnected = 103,
    Conflict = 104,
    Transport = 105,
    AuthRejected = 106,
    FrameTooLarge = 107,
    NetMissing = 110,
    WorldUnavailable = 111,
}
