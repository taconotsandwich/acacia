namespace Acacia.Engine;

/// <summary>Links a script to its documentation page.</summary>
/// <remarks>
/// The editor offers the page from the script's inspector header. The URL
/// must be absolute <c>http://</c> or <c>https://</c> with a host and no
/// whitespace; anything else is a compile error.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
[NoRustTwin("Rust spells this as the help_url argument of the script attribute.")]
public sealed class HelpUrlAttribute : Attribute
{
    /// <summary>The documentation page, an absolute http(s) URL.</summary>
    public string Url { get; }

    /// <summary>Links the script to the page at <paramref name="url"/>.</summary>
    public HelpUrlAttribute(string url) => Url = url;
}
