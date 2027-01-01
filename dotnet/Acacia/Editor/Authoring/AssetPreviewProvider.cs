namespace Acacia.Editor.Authoring;

/// <summary>
/// Previews assets in the Asset Preview panel. Every call runs on the editor's
/// session thread and must not block: start long work in <see cref="Open"/> and
/// report it from <see cref="Poll"/>. What a call throws shows in the panel.
/// </summary>
public abstract class AssetPreviewProvider
{
    protected abstract AssetPreviewProviderDescriptor Descriptor { get; }

    /// <summary>
    /// Start previewing an asset. The editor holds one preview at a time and releases the last one first.
    /// </summary>
    protected abstract AssetPreviewAnswer Open(AssetPreviewRequest request);

    /// <summary>
    /// Report how far the preview <paramref name="request"/> has come, on each tick while it is pending.
    /// </summary>
    protected abstract AssetPreviewAnswer Poll(ulong request);

    /// <summary>
    /// Free what the preview <paramref name="request"/> holds. The asset changed,
    /// the panel closed, the project closed or this code is reloading. It may
    /// have failed or been released already.
    /// </summary>
    protected abstract void Release(ulong request);

    internal AssetPreviewProviderDescriptor CallDescriptor() => Descriptor;

    internal AssetPreviewAnswer CallOpen(AssetPreviewRequest request) => Open(request);

    internal AssetPreviewAnswer CallPoll(ulong request) => Poll(request);

    internal void CallRelease(ulong request) => Release(request);
}
