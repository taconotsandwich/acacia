using System.Text;

namespace Acacia.Engine.Audio;

public sealed unsafe class MidiSampleBank : IDisposable
{
    private readonly MidiHandle _handle;
    internal MidiHandle Handle => _handle;

    private MidiSampleBank(ulong id) => _handle = new(id);

    public static MidiSampleBank FromDls(ReadOnlySpan<byte> bytes, MidiBankOptions? options = null)
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        return FromDls(memory, bytes, options);
    }

    internal static MidiSampleBank FromDls(
        AudioMemory memory,
        ReadOnlySpan<byte> bytes,
        MidiBankOptions? options = null
    )
    {
        ArgumentNullException.ThrowIfNull(memory);
        var limits = (options ?? new MidiBankOptions()).ToNative();
        ulong id;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_bank_from_dls(
                    memory.RequireHandle(),
                    (IntPtr)data,
                    (uint)bytes.Length,
                    (IntPtr)(&limits),
                    (IntPtr)(&id)
                ),
                "DLS sample-bank loading failed"
            );
        return new(id);
    }

    public MidiSampleBank(
        IReadOnlyList<AudioClipAsset> samples,
        IReadOnlyList<MidiInstrument> instruments,
        MidiBankOptions? options = null
    )
    {
        ArgumentNullException.ThrowIfNull(samples);
        ArgumentNullException.ThrowIfNull(instruments);
        using AudioMemory memory = AudioMemory.FromRuntime();
        _handle = new(Create(memory, samples, instruments, options));
    }

    internal MidiSampleBank(
        AudioMemory memory,
        IReadOnlyList<AudioClipAsset> samples,
        IReadOnlyList<MidiInstrument> instruments,
        MidiBankOptions? options = null
    ) => _handle = new(Create(memory, samples, instruments, options));

    private static ulong Create(
        AudioMemory memory,
        IReadOnlyList<AudioClipAsset> samples,
        IReadOnlyList<MidiInstrument> instruments,
        MidiBankOptions? options
    )
    {
        ArgumentNullException.ThrowIfNull(samples);
        ArgumentNullException.ThrowIfNull(instruments);
        ArgumentNullException.ThrowIfNull(memory);
        var limits = (options ?? new MidiBankOptions()).ToNative();
        AudioGuards.RequireParameter(
            samples.Count > 0
                && samples.Count <= limits.MaxSamples
                && instruments.Count > 0
                && instruments.Count <= limits.MaxInstruments,
            "MIDI sample bank",
            "sample or instrument count is empty or exceeds its budget"
        );
        ulong[] handles = new ulong[samples.Count];
        for (int index = 0; index < handles.Length; index++)
        {
            ArgumentNullException.ThrowIfNull(samples[index]);
            handles[index] = samples[index].Handle;
        }
        var definitions = new FfiMidiInstrument[instruments.Count];
        var regions = new List<FfiMidiRegion>();
        using var names = new MemoryStream();
        for (int index = 0; index < definitions.Length; index++)
        {
            var instrument = instruments[index];
            ArgumentNullException.ThrowIfNull(instrument);
            ArgumentNullException.ThrowIfNull(instrument.Name);
            ArgumentNullException.ThrowIfNull(instrument.Regions);
            int nameLength = Encoding.UTF8.GetByteCount(instrument.Name);
            AudioGuards.RequireParameter(
                nameLength <= 4096 && instrument.Regions.Count != 0,
                "MIDI sample bank",
                "invalid instrument locale, name or empty region list"
            );
            AudioGuards.RequireParameter(
                (ulong)regions.Count + (uint)instrument.Regions.Count <= limits.MaxRegions,
                "MIDI sample bank",
                "sample-bank region budget exceeded"
            );
            byte[] name = Encoding.UTF8.GetBytes(instrument.Name);
            definitions[index] = new()
            {
                Bank = instrument.Bank,
                Program = instrument.Program,
                Drums = instrument.Drums ? (byte)1 : (byte)0,
                Articulation = instrument.Articulation.ToNative(),
                FirstRegion = (uint)regions.Count,
                RegionCount = (uint)instrument.Regions.Count,
                NameOffset = (uint)names.Length,
                NameLength = (uint)nameLength,
            };
            names.Write(name);
            foreach (var region in instrument.Regions)
                regions.Add(region.ToNative());
        }
        byte[] text = names.ToArray();
        FfiMidiRegion[] nativeRegions = regions.ToArray();
        ulong id;
        fixed (ulong* clips = handles)
        fixed (FfiMidiInstrument* definition = definitions)
        fixed (FfiMidiRegion* region = nativeRegions)
        fixed (byte* name = text)
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_bank_create(
                    memory.RequireHandle(),
                    (IntPtr)clips,
                    (uint)handles.Length,
                    (IntPtr)definition,
                    (uint)definitions.Length,
                    (IntPtr)region,
                    (uint)nativeRegions.Length,
                    (IntPtr)name,
                    (uint)text.Length,
                    (IntPtr)(&limits),
                    (IntPtr)(&id)
                ),
                "MIDI sample-bank creation failed"
            );
        return id;
    }

    public MidiBankInfo Info
    {
        get
        {
            lock (_handle.Gate)
            {
                FfiMidiBankInfo value;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_bank_info(_handle.Id, (IntPtr)(&value)),
                    "MIDI bank info failed"
                );
                return new((long)value.DecodedBytes, (int)value.Samples, (int)value.Instruments);
            }
        }
    }

    public AssetHandle<AudioClipAsset> GetSample(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        lock (_handle.Gate)
        {
            byte* uuid = stackalloc byte[16];
            ulong id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_bank_sample(_handle.Id, (uint)index, (IntPtr)uuid, (IntPtr)(&id)),
                "MIDI bank sample read failed"
            );
            return AudioClipAsset.FromNative(uuid, id);
        }
    }

    public MidiInstrument GetInstrument(int index)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(index);
        lock (_handle.Gate)
        {
            ulong id = _handle.Id;
            FfiMidiInstrument value;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_bank_instrument(id, (uint)index, (IntPtr)(&value)),
                "MIDI instrument read failed"
            );
            string name = MidiNative.ReadText(
                (data, capacity) =>
                    NativeMethods.acacia_audio_midi_bank_instrument_name(id, (uint)index, data, capacity)
            );
            var regions = new MidiRegion[checked((int)value.RegionCount)];
            for (uint region = 0; region < regions.Length; region++)
            {
                FfiMidiRegion native;
                AudioInterop.Check(
                    NativeMethods.acacia_audio_midi_bank_region(id, (uint)index, region, (IntPtr)(&native)),
                    "MIDI region read failed"
                );
                regions[region] = MidiRegion.FromNative(native);
            }
            return new()
            {
                Bank = value.Bank,
                Program = value.Program,
                Drums = value.Drums != 0,
                Name = name,
                Regions = Array.AsReadOnly(regions),
                Articulation = MidiArticulation.FromNative(value.Articulation),
            };
        }
    }

    public MidiInstrument? FindInstrument(ushort bank, byte program, bool drums = false)
    {
        lock (_handle.Gate)
        {
            int index;
            AudioInterop.Check(
                NativeMethods.acacia_audio_midi_bank_find(
                    _handle.Id,
                    bank,
                    program,
                    drums ? (byte)1 : (byte)0,
                    (IntPtr)(&index)
                ),
                "MIDI instrument lookup failed"
            );
            return index < 0 ? null : GetInstrument((int)((uint)index));
        }
    }

    public void Dispose() => _handle.Dispose();
}
