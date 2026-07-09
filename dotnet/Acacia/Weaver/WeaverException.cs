namespace Acacia.Weaver;

/// <summary>
/// A weave failure with a message suitable for direct display in the build log.
/// </summary>
/// <remarks>
/// The build must fail loudly rather than ship an unwoven assembly, so every
/// recoverable-looking condition (missing engine reference, unresolvable
/// dependency, malformed marker type) is raised as this exception and turned
/// into a non-zero exit with a single-line diagnostic by the entry point.
/// </remarks>
public sealed class WeaverException : Exception
{
    public WeaverException(string message) : base(message)
    {
    }

    public WeaverException(string message, Exception inner) : base(message, inner)
    {
    }
}
