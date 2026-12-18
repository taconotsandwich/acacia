namespace Acacia.Engine.Audio;

[AssetCatalogType("acacia.audio.sourcegraph")]
public sealed class AudioSourceGraphDefinitionAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioSourceGraphDefinitionAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;

    public unsafe AudioSourceGraphDefinition Definition
    {
        get
        {
            int count = NativeMethods.acacia_audio_source_graph_read(Handle, IntPtr.Zero, 0);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Source graph read failed"));
            var bytes = new byte[count];
            fixed (byte* data = bytes)
            {
                int read = NativeMethods.acacia_audio_source_graph_read(Handle, (IntPtr)data, (uint)bytes.Length);
                if (read != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Source graph read failed"));
            }
            return AudioSourceGraphDefinition.FromRuntimeBytes(bytes);
        }
    }
}
