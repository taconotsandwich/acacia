namespace Acacia.Engine;

/// <summary>The roles of a game, client and server, that something belongs to.</summary>
/// <remarks>
/// The values are the native <c>RoleScope</c> codes: <see cref="Any"/> = 0,
/// <see cref="Client"/> = 1, <see cref="Server"/> = 2.
/// </remarks>
public enum RoleScope : byte
{
    /// <summary>Belongs to both roles.</summary>
    Any = 0,

    /// <summary>Belongs to the client only.</summary>
    Client = 1,

    /// <summary>Belongs to the server only.</summary>
    Server = 2,
}
