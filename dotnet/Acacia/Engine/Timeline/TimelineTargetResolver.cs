namespace Acacia.Engine.Timeline;

/// <summary>
/// Resolves the <see cref="TimelineTrack.TargetPath"/> string to a live <see cref="Node"/>
/// relative to a <see cref="TimelinePlayer"/>'s owning node.
/// </summary>
/// <remarks>
/// <para>
/// Supported segments:
/// </para>
/// <list type="bullet">
/// <item><description><c>""</c> or <c>"."</c> -- the owning node.</description></item>
/// <item><description><c>".."</c> -- the owning node's parent.</description></item>
/// <item><description>Any other segment -- a direct child with that name.</description></item>
/// </list>
/// <para>
/// Slash-separated segments compose. <c>"../Sibling"</c> walks up then to a sibling;
/// <c>"A/B/C"</c> is a nested child path; <c>"."</c> returns the owner unchanged.
/// </para>
/// <para>
/// This intentionally substitutes the unambiguous <c>".."</c> for the spec's literal
/// <c>"Parent"</c> example token (spec section 10) -- the engine's <see cref="Node.GetNode"/>
/// already supports child paths, and using <c>".."</c> avoids the collision that would
/// otherwise occur if a child is genuinely named <c>"Parent"</c>.
/// </para>
/// </remarks>
public static class TimelineTargetResolver
{
    /// <summary>
    /// Resolve <paramref name="targetPath"/> against <paramref name="owner"/>. Returns null
    /// when any segment fails to match (the caller decides whether that warrants a warning
    /// or a silent skip; spec section 10 says timeline load logs a warning and skips the
    /// track).
    /// </summary>
    public static Node? Resolve(Node owner, string? targetPath)
    {
        ArgumentNullException.ThrowIfNull(owner);
        if (string.IsNullOrEmpty(targetPath) || targetPath == ".") return owner;

        Node? current = owner;
        foreach (var segment in targetPath.Split('/', StringSplitOptions.RemoveEmptyEntries))
        {
            if (current is null) return null;
            current = segment switch
            {
                "." => current,
                ".." => current.Parent,
                _ => current.GetNode(new NodePath(segment)),
            };
        }
        return current;
    }
}
