namespace Acacia.Engine;

/// <summary>Why <see cref="Application.OpenUrl(string)"/> opened nothing.</summary>
public enum OpenUrlError : byte
{
    /// <summary>The URL is not a valid absolute URI.</summary>
    InvalidUrl = 0,

    /// <summary>This platform has no opener for external URLs.</summary>
    UnsupportedPlatform = 1,

    /// <summary>This build cannot open URLs.</summary>
    Unavailable = 2,

    /// <summary>The platform shell failed to start the opener.</summary>
    SpawnProcess = 3,
}
