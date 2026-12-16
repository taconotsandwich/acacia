namespace Acacia.Engine.UI;

/// <summary>
/// Where a read of the retained action stream starts. A consumer keeps its own
/// cursor and passes the previous read's <see cref="UIActionBatch.NextCursor"/>
/// back, so reading never drains the stream for anybody else.
/// </summary>
internal readonly record struct UIActionCursor(ulong Value)
{
    /// <summary>The cursor a consumer that has read nothing yet starts from.</summary>
    public static UIActionCursor Start => default;
}
