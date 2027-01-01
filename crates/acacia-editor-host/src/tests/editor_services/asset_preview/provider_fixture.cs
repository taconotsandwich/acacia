// The preview provider of the paired tests, for the CoreCLR backend.
// provider_fixture.rs is the same provider for Rust.

using System.Collections.Generic;
using Acacia.Editor;
using Acacia.Editor.Authoring;
using Acacia.Engine;

public static class SwatchPreviewHooks
{
    internal static void Log(string line) => System.IO.File.AppendAllText(__LOG_PATH__, line + "\n");

    [OnCodeInitializing]
    private static void Initializing() => AssetPreviewProviderRegistry.Register(() => new SwatchPreview());

    [OnCodeUnloading]
    private static void Unloading() => Log("unloading");
}

// Finishes in the order it opened, on the next poll of any preview: a slow load
// that does not hear about a release, as a real background load does not.
public sealed class SwatchPreview : AssetPreviewProvider
{
    private readonly Queue<(ulong Request, AssetId Asset)> opened = new();

    protected override AssetPreviewProviderDescriptor Descriptor =>
        new("fixture.preview", "Swatch Preview", new[] { ".wavefixture", ".acaciadata" }, 0, new[] { "PaletteSwatch" });

    protected override AssetPreviewAnswer Open(AssetPreviewRequest request)
    {
        SwatchPreviewHooks.Log($"open:{request.Request}:{request.Asset.Id}:{request.Asset.DataType ?? "none"}");
        if (request.Asset.Path.Contains("broken"))
        {
            throw new System.InvalidOperationException("no decoder");
        }

        opened.Enqueue((request.Request, request.Asset.Id));
        return AssetPreviewAnswer.Pending(request.Request);
    }

    protected override AssetPreviewAnswer Poll(ulong request)
    {
        SwatchPreviewHooks.Log($"poll:{request}");
        return opened.TryDequeue(out var next)
            ? AssetPreviewAnswer.Ready(next.Request, $"preview of {next.Asset}")
            : AssetPreviewAnswer.Pending(request);
    }

    protected override void Release(ulong request) => SwatchPreviewHooks.Log($"release:{request}");
}
