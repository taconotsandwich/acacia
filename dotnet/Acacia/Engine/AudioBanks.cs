using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public enum AudioBankAssetKind : byte { Clip, Event, SourceGraph, Snapshot, LanguageVariants, SurfaceMaterial }

/// <summary>How a surface treats sound passing through it and reflecting off it.
/// Insert it into a bank to keep it resident for the rooms and rays that name it.</summary>
[AssetCatalogType("acacia.audio.audiosurfacematerial")]
public sealed class AudioSurfaceMaterialAsset : Asset
{
    private readonly AssetServerAssetState _state;

    internal AudioSurfaceMaterialAsset(AssetId id, ulong handle)
    {
        Id = id;
        _state = new AssetServerAssetState(handle);
    }

    internal ulong Handle => _state.Handle;
}

public enum AudioCodec : byte { Wav, Vorbis, Opus, Flac, Qoa, Mp3 }

/// <summary>MaxFrames bounds buffered decoding and scans of streams without
/// a declared length. Known-length streaming accepts zero.</summary>
public readonly record struct AudioBankLoadOptions(AudioCodec Codec, AudioClipLoadType LoadType, ulong MaxFrames)
{
    internal void Validate()
    {
        EnumGuards.ThrowIfUndefined(Codec, nameof(Codec));
        EnumGuards.ThrowIfUndefined(LoadType, nameof(LoadType));
        if (LoadType == AudioClipLoadType.Buffer) ArgumentOutOfRangeException.ThrowIfZero(MaxFrames);
    }
}

/// <summary>Resident sample payloads, counted once per shared allocation. DSP,
/// metadata and separately bounded stream/recording buffers are excluded.
/// PeakBytes includes admitted decode reservations and their headroom.</summary>
public readonly record struct AudioSampleMemory(ulong LimitBytes, ulong PcmBytes, ulong EncodedBytes, ulong PeakBytes, ulong RejectedAllocations)
{
    public ulong ResidentBytes => checked(PcmBytes + EncodedBytes);
    internal static AudioSampleMemory FromNative(FfiAudioSampleMemory value) =>
        new(value.LimitBytes, value.PcmBytes, value.EncodedBytes, value.PeakBytes, value.RejectedAllocations);
}

public static class AudioBanks
{
    public static unsafe AudioBank Create(string name)
    {
        byte[] utf8 = Name(name);
        ulong id;
        fixed (byte* text = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_create((IntPtr)text, utf8.Length, (IntPtr)(&id)), "Audio bank creation failed");
        return new(id);
    }

    public static unsafe IReadOnlyList<AudioBank> List()
    {
        ulong* ids = stackalloc ulong[128];
        uint count;
        AudioInterop.Check(NativeMethods.acacia_audio_bank_list((IntPtr)ids, 128, (IntPtr)(&count)), "Audio bank listing failed");
        var banks = new AudioBank[count];
        for (int index = 0; index < banks.Length; index++) banks[index] = new(ids[index]);
        return Array.AsReadOnly(banks);
    }

    /// <summary>Unload unpinned banks in least-recently-used order. The returned
    /// residency can exceed the target while external handles or voices retain data.</summary>
    public static unsafe AudioSampleMemory Trim(ulong targetBytes)
    {
        FfiAudioSampleMemory value;
        AudioInterop.Check(NativeMethods.acacia_audio_bank_trim(targetBytes, (IntPtr)(&value)), "Audio bank trim failed");
        return AudioSampleMemory.FromNative(value);
    }

    internal static byte[] Name(string value)
    {
        ArgumentException.ThrowIfNullOrEmpty(value);
        if (value.Any(char.IsControl)) throw new ArgumentException("Audio bank names cannot contain control characters.", nameof(value));
        byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        if (utf8.Length > 256) throw new ArgumentException("Audio bank names are limited to 256 UTF-8 bytes.", nameof(value));
        return utf8;
    }
}

/// <summary>Runtime bank identity. Unload releases the bank's references;
/// already retrieved clips and playing voices remain valid.</summary>
public readonly record struct AudioBank(ulong Value)
{
    private ulong RequireId() => Value != 0
        ? Value
        : throw new InvalidOperationException("Audio bank handle is empty.");

    private unsafe FfiAudioBankInfo Info
    {
        get
        {
            FfiAudioBankInfo value;
            AudioInterop.Check(NativeMethods.acacia_audio_bank_get_info(RequireId(), (IntPtr)(&value)), "Audio bank info read failed");
            return value;
        }
    }

    public string Name
    {
        get
        {
            ulong id = RequireId();
            return AudioInterop.ReadText(0, (_, buffer, length) => NativeMethods.acacia_audio_bank_get_name(id, buffer, length));
        }
    }

    public uint AssetCount => Info.AssetCount;
    public uint ResidencyLeases => Info.ResidencyLeases;
    public bool Unloading => AudioInterop.ReadBool(Info.Unloading, "Invalid bank unload state");

    /// <summary>Retain every bank entry until disposal, including across a
    /// pending unload. Dispose outside audio processor callbacks.</summary>
    public unsafe AudioBankLease Retain()
    {
        ulong lease;
        AudioInterop.Check(NativeMethods.acacia_audio_bank_retain(RequireId(), (IntPtr)(&lease)), "Audio bank retain failed");
        return new AudioBankLease(this, lease);
    }
    public bool Pinned
    {
        get => Info.Pinned != 0;
        set => AudioInterop.Check(NativeMethods.acacia_audio_bank_set_pinned(RequireId(), value ? (byte)1 : (byte)0), "Audio bank pin change failed");
    }

    public IReadOnlyList<string> AssetNames
    {
        get
        {
            ulong id = RequireId();
            string names = AudioInterop.ReadText(0, (_, buffer, length) => NativeMethods.acacia_audio_bank_get_asset_names(id, buffer, length));
            return Array.AsReadOnly(names.Length == 0 ? Array.Empty<string>() : names.Split('\n'));
        }
    }

    public unsafe void Insert(string name, Asset asset)
    {
        ulong id = RequireId();
        ArgumentNullException.ThrowIfNull(asset);
        ulong handle = asset switch
        {
            AudioClipAsset clip => clip.Handle,
            AudioEventAsset audioEvent => audioEvent.Handle,
            AudioSourceGraphAsset graph => graph.Handle,
            AudioSnapshotAsset snapshot => snapshot.Handle,
            AudioLanguageVariantsAsset language => language.Handle,
            AudioSurfaceMaterialAsset material => material.Handle,
            _ => throw new ArgumentException("Asset is not an audio bank asset.", nameof(asset)),
        };
        byte[] utf8 = AudioBanks.Name(name);
        fixed (byte* text = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_insert_asset(id, (IntPtr)text, utf8.Length, handle), "Audio bank asset insertion failed");
        GC.KeepAlive(asset);
    }

    public unsafe AssetHandle<T> Asset<T>(string name) where T : Asset
    {
        ulong bank = RequireId();
        AudioBankAssetKind kind = typeof(T) == typeof(AudioClipAsset) ? AudioBankAssetKind.Clip
            : typeof(T) == typeof(AudioEventAsset) ? AudioBankAssetKind.Event
            : typeof(T) == typeof(AudioSourceGraphAsset) ? AudioBankAssetKind.SourceGraph
            : typeof(T) == typeof(AudioSnapshotAsset) ? AudioBankAssetKind.Snapshot
            : typeof(T) == typeof(AudioLanguageVariantsAsset) ? AudioBankAssetKind.LanguageVariants
            : typeof(T) == typeof(AudioSurfaceMaterialAsset) ? AudioBankAssetKind.SurfaceMaterial
            : throw new ArgumentException("Type is not an audio bank asset.");
        byte[] utf8 = AudioBanks.Name(name);
        byte* bytes = stackalloc byte[16];
        ulong handle;
        fixed (byte* text = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_get_asset(bank, (IntPtr)text, utf8.Length, (byte)kind, (IntPtr)bytes, (IntPtr)(&handle)), "Audio bank asset lookup failed");
        try
        {
            var id = AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(bytes, 16)));
            Asset value = kind switch
            {
                AudioBankAssetKind.Clip => new AudioClipAsset(id, handle),
                AudioBankAssetKind.Event => new AudioEventAsset(id, handle),
                AudioBankAssetKind.SourceGraph => new AudioSourceGraphAsset(id, handle),
                AudioBankAssetKind.Snapshot => new AudioSnapshotAsset(id, handle),
                AudioBankAssetKind.LanguageVariants => new AudioLanguageVariantsAsset(id, handle),
                AudioBankAssetKind.SurfaceMaterial => new AudioSurfaceMaterialAsset(id, handle),
                _ => throw new InvalidOperationException("Unknown bank asset kind."),
            };
            return new AssetHandle<T>(AssetRef<T>.From(id), handle, (T)value);
        }
        catch
        {
            NativeMethods.acacia_asset_handle_release(handle);
            throw;
        }
    }

    public unsafe AudioBankAssetKind AssetKind(string name)
    {
        ulong id = RequireId();
        byte[] utf8 = AudioBanks.Name(name);
        byte kind;
        fixed (byte* text = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_get_asset_kind(id, (IntPtr)text, utf8.Length, (IntPtr)(&kind)), "Audio bank asset kind read failed");
        var result = (AudioBankAssetKind)kind;
        if (!EnumGuards.IsDefined(result)) throw new InvalidOperationException("Unknown bank asset kind.");
        return result;
    }

    public unsafe void RemoveAsset(string name)
    {
        ulong id = RequireId();
        byte[] utf8 = AudioBanks.Name(name);
        fixed (byte* text = utf8)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_remove_asset(id, (IntPtr)text, utf8.Length), "Audio bank clip removal failed");
    }

    public unsafe string AssetReference(string name)
    {
        ulong id = RequireId();
        byte[] utf8 = AudioBanks.Name(name);
        return AudioInterop.ReadText(0, (_, buffer, length) =>
        {
            fixed (byte* text = utf8)
                return NativeMethods.acacia_audio_bank_asset_reference(id, (IntPtr)text, utf8.Length, buffer, length);
        });
    }

    public void Unload() => AudioInterop.Check(NativeMethods.acacia_audio_bank_unload(RequireId()), "Audio bank unload failed");

    /// <summary>Synchronous bounded decode, or a file-backed streaming clip.
    /// Requires local filesystem access on the current runtime platform.</summary>
    public unsafe void LoadClip(string name, string path, AudioBankLoadOptions options)
    {
        ulong id = RequireId();
        options.Validate();
        ArgumentException.ThrowIfNullOrEmpty(path);
        byte[] key = AudioBanks.Name(name);
        byte[] file = RuntimeReferenceGuards.StrictUtf8.GetBytes(path);
        fixed (byte* keyPtr = key)
        fixed (byte* pathPtr = file)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_load_file(id, (IntPtr)keyPtr, key.Length,
                (IntPtr)pathPtr, file.Length, (byte)options.Codec, (byte)options.LoadType, options.MaxFrames), "Audio bank file load failed");
    }

    /// <summary>Copies encoded bytes after budget admission, then decodes or
    /// retains them for streaming. Buffered decoding reserves staging memory too.</summary>
    public unsafe void LoadClip(string name, ReadOnlySpan<byte> encoded, AudioBankLoadOptions options)
    {
        ulong id = RequireId();
        options.Validate();
        if (encoded.IsEmpty) throw new ArgumentException("Encoded audio is empty.", nameof(encoded));
        byte[] key = AudioBanks.Name(name);
        fixed (byte* keyPtr = key)
        fixed (byte* data = encoded)
            AudioInterop.Check(NativeMethods.acacia_audio_bank_load_bytes(id, (IntPtr)keyPtr, key.Length,
                (IntPtr)data, (uint)encoded.Length, (byte)options.Codec, (byte)options.LoadType, options.MaxFrames), "Audio bank encoded load failed");
    }
}
