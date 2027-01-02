namespace Acacia.Engine;

public partial class Node
{
    /// <summary>The tags of the node.</summary>
    public IReadOnlyList<TagId> Tags
    {
        get
        {
            EnsureAlive();
            unsafe
            {
                int required = NativeMethods.acacia_node_tags_get(Inner, IntPtr.Zero, 0);
                if (required == int.MinValue)
                    throw new InvalidOperationException("Cannot read node tags.");
                if (required == 0)
                    return Array.Empty<TagId>();
                byte[] buffer = new byte[-required];
                fixed (byte* ptr = buffer)
                {
                    int written = NativeMethods.acacia_node_tags_get(Inner, (IntPtr)ptr, buffer.Length);
                    if (written < 0 || written > buffer.Length)
                        throw new InvalidOperationException("Node tag buffer changed during read.");
                    return RuntimeReferenceGuards
                        .StrictUtf8.GetString(buffer, 0, written)
                        .Split('\n', StringSplitOptions.RemoveEmptyEntries)
                        .Select(static name => new TagId(name))
                        .ToArray();
                }
            }
        }
    }

    public void SetTags(params TagId[] tags) => ChangeTags(tags, 0);

    public void AddTag(TagId tag) => ChangeTags(new[] { tag }, 1);

    public void RemoveTag(TagId tag) => ChangeTags(new[] { tag }, 2);

    public bool HasTag(TagId tag) => MatchesTags(new TagQuery(new[] { tag }, TagQueryMode.Any));

    public bool HasTagOrDescendant(TagId tag) =>
        MatchesTags(new TagQuery(new[] { tag }, TagQueryMode.Any, TagMatch.Descendants));

    public bool MatchesTags(TagQuery query)
    {
        ArgumentNullException.ThrowIfNull(query);
        EnsureAlive();
        return WithTagUtf8(query.Encode(), (ptr, len) =>
        {
            int result = NativeMethods.acacia_node_tags_match(Inner, ptr, len, (byte)query.Mode, (byte)query.Matching);
            if (result < 0)
                throw new InvalidOperationException("Invalid or unregistered tag query.");
            return result != 0;
        });
    }

    private void ChangeTags(TagId[] tags, byte operation)
    {
        var query = new TagQuery(tags, TagQueryMode.All);
        EnsureAlive();
        WithTagUtf8(query.Encode(), (ptr, len) =>
        {
            var status = NativeMethods.acacia_node_tags_change(Inner, ptr, len, operation);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Node tag change failed", status));
            return status;
        });
    }

    private static unsafe T WithTagUtf8<T>(string value, Func<IntPtr, int, T> action)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(value + "\0");
        fixed (byte* ptr = bytes)
            return action((IntPtr)ptr, bytes.Length - 1);
    }
}
