namespace Acacia.Engine;

internal readonly record struct AudioPlugin
{
    internal AudioPlugin(ulong id) => Id = id;

    public ulong Id { get; }

    public string Name
    {
        get
        {
            ulong id = Id;
            return AudioInterop.ReadText(0, (_, buffer, capacity) =>
                NativeMethods.acacia_audio_plugin_get_name(id, buffer, capacity)
            );
        }
    }

    public string Path
    {
        get
        {
            ulong id = Id;
            return AudioInterop.ReadText(0, (_, buffer, capacity) =>
                NativeMethods.acacia_audio_plugin_get_path(id, buffer, capacity)
            );
        }
    }

    /// <summary>Factory identities originally published by this plugin. An entry
    /// may have been explicitly unregistered while live instances finish.</summary>
    public unsafe AudioProcessor[] Processors
    {
        get
        {
            int count = NativeMethods.acacia_audio_plugin_get_processor_count(Id);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio plugin processor enumeration failed"));
            var processors = new AudioProcessor[count];
            for (int index = 0; index < count; index++)
            {
                ulong id;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_plugin_get_processor_at(Id, (uint)index, (IntPtr)(&id)),
                    "Audio plugin processor enumeration failed"
                );
                processors[index] = new AudioProcessor(id);
            }
            return processors;
        }
    }

    /// <summary>Refuses while an instance, queued processor, or external factory
    /// lease is still alive. Successful unload unregisters remaining factories.</summary>
    public void Unload() =>
        AudioInterop.Check(NativeMethods.acacia_audio_plugin_unload(Id), "Audio plugin unload failed");
}
