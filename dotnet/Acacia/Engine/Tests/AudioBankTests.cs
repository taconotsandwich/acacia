using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class AudioBankTests
{
    [Fact]
    public void SampleMemoryFieldsAndOwnedClipPayloadSizesCrossTheNativeBoundary()
    {
        Assert.Equal(40, Marshal.SizeOf<FfiAudioSampleMemory>());
        Assert.Equal(24, Marshal.SizeOf<FfiAudioBankInfo>());
        var memory = AudioSampleMemory.FromNative(
            new()
            {
                LimitBytes = 1024,
                PcmBytes = 128,
                EncodedBytes = 64,
                PeakBytes = 256,
                RejectedAllocations = 2,
            }
        );
        Assert.Equal(192, memory.ResidentBytes);
        Assert.Equal(1024, memory.LimitBytes);
        Assert.Equal(256, memory.PeakBytes);
        Assert.Equal(2UL, memory.RejectedAllocations);
        using var handle = RuntimeAudioClip.Buffered([0.25f, -0.25f], 48_000, 1);
        Assert.Equal(8, handle.Asset.SampleBytes);
        Assert.Equal(2UL, handle.Asset.Frames);
        var clip = handle.Asset;
        handle.Dispose();
        Assert.Throws<InvalidOperationException>(() => clip.SampleBytes);
        Assert.Throws<InvalidOperationException>(() => clip.Frames);
    }

    [Fact]
    public void BankEntryPointsRejectInvalidNamesHandlesAndLoadOptions()
    {
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => AudioBanks.Create(""));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => AudioBanks.Create("a\nb"));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => AudioBanks.Create(new string('x', 257)));
        Assert.Throws<InvalidOperationException>(() => default(AudioBank).Unload());
        Assert.Throws<InvalidOperationException>(() => default(AudioBank).Retain());
        var bank = new AudioBank(123);
        Assert.Equal(123UL, bank.Value);
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            bank.LoadClip("tone", "tone.wav", new(AudioCodec.Wav, AudioClipLoadType.Buffer, 0))
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            bank.LoadClip("", "tone.wav", new(AudioCodec.Wav, AudioClipLoadType.Streaming, 0))
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            bank.LoadClip("tone", "tone.wav", new((AudioCodec)99, AudioClipLoadType.Streaming, 0))
        );
        Assert.Throws<ArgumentException>(() =>
            bank.LoadClip("tone", ReadOnlySpan<byte>.Empty, new(AudioCodec.Wav, AudioClipLoadType.Streaming, 0))
        );
        Assert.Equal(
            "invalid audio parameter audio bank: unknown bank asset",
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bank.Asset<AudioClipAsset>("a\0b")).Message
        );
        Assert.Equal(
            "invalid audio parameter audio bank: bank asset type does not match",
            AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bank.Asset<Asset>("tone")).Message
        );
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bank.AssetKind(""));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bank.RemoveAsset(new string('x', 257)));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() => bank.AssetReference("a\0b"));
        AudioExceptionTests.Refused<AudioError.InvalidParameter>(() =>
            bank.Insert("a\nb", new AudioLanguageVariantsAsset(AssetId.New(), ulong.MaxValue))
        );
        Assert.Throws<ArgumentNullException>(() => bank.Insert("tone", null!));
    }

    [Fact]
    public void LanguageDocumentsAreNamedByTheNativeBankKind()
    {
        Assert.Equal((byte)4, (byte)AudioBankAssetKind.LanguageVariants);
        var bank = new AudioBank(1);
        Assert.Throws<InvalidOperationException>(() => bank.Asset<AudioLanguageVariantsAsset>("line"));
        Assert.Throws<InvalidOperationException>(() =>
            bank.Insert("line", new AudioLanguageVariantsAsset(AssetId.New(), ulong.MaxValue))
        );
    }

    [Fact]
    public void BankOperationsReportUnavailableRuntimeThroughTheNativeBindings()
    {
        Assert.Throws<InvalidOperationException>(() => AudioMemory.FromRuntime());
        Assert.Throws<InvalidOperationException>(() => AudioBanks.Create("music"));
        Assert.Throws<InvalidOperationException>(() => AudioBanks.List());
        Assert.Throws<ArgumentOutOfRangeException>(() => AudioBanks.Trim(-1));
        Assert.Throws<InvalidOperationException>(() => AudioBanks.Trim(0));
        using var clip = RuntimeAudioClip.Buffered([0.25f], 48_000, 1);
        Assert.Throws<ArgumentNullException>(() => new AudioClipAnalysis(null!));
        Assert.Throws<InvalidOperationException>(() => new AudioClipAnalysis(clip.Asset));
        Assert.Throws<InvalidOperationException>(() => AudioInput.Open(new AudioInputOptions()));
        Assert.Throws<InvalidOperationException>(() => new AudioSourceGraphDefinition().Prepare(48_000));
        Assert.Throws<InvalidOperationException>(() => MidiFile.Parse(ReadOnlySpan<byte>.Empty));
        Assert.Throws<InvalidOperationException>(() => MidiSampleBank.FromDls(ReadOnlySpan<byte>.Empty));
        Assert.Throws<ArgumentNullException>(() => new MidiSampleBank(null!, []));
        Assert.Throws<ArgumentNullException>(() => new MidiSampleBank([], null!));
        Assert.Throws<InvalidOperationException>(() => new MidiSampleBank([], []));
        var bank = new AudioBank(1);
        Assert.Throws<InvalidOperationException>(() => bank.Name);
        Assert.Throws<InvalidOperationException>(() => bank.AssetCount);
        Assert.Throws<InvalidOperationException>(() => bank.ResidencyLeases);
        Assert.Throws<InvalidOperationException>(() => bank.Unloading);
        Assert.Throws<InvalidOperationException>(() => bank.Retain());
        Assert.Throws<InvalidOperationException>(() => bank.Pinned);
        Assert.Throws<InvalidOperationException>(() => bank.Pinned = false);
        Assert.Throws<InvalidOperationException>(() => bank.AssetNames);
        Assert.Throws<InvalidOperationException>(() => bank.Asset<AudioClipAsset>("tone"));
        Assert.Throws<InvalidOperationException>(() => bank.RemoveAsset("tone"));
        Assert.Throws<InvalidOperationException>(() => bank.AssetReference("tone"));
        Assert.Throws<InvalidOperationException>(() => bank.Unload());
        Assert.Throws<InvalidOperationException>(() => bank.Insert("tone", clip.Asset));
        Assert.Throws<InvalidOperationException>(() =>
            bank.LoadClip("tone", "tone.wav", new(AudioCodec.Wav, AudioClipLoadType.Buffer, 4))
        );
        Assert.Throws<InvalidOperationException>(() =>
            bank.LoadClip("tone", new byte[] { 1 }, new(AudioCodec.Wav, AudioClipLoadType.Buffer, 4))
        );
    }

    [Fact]
    public async Task IndependentMemoryBudgetsCanMoveBetweenThreadsAndReleaseWithoutAWorld()
    {
        using var memory = AudioMemory.Create();
        using var separate = AudioMemory.Create();
        Assert.Throws<ArgumentOutOfRangeException>(() => memory.Usage((AudioMemoryCategory)255));
        Assert.Throws<ArgumentOutOfRangeException>(() => memory.SetLimit(1, (AudioMemoryCategory)255));
        Assert.Equal(0, memory.Samples.ResidentBytes);
        await Task.Run(
            () =>
            {
                memory.SetLimit(1024);
                memory.SetLimit(512, AudioMemoryCategory.Analysis);
            },
            TestContext.Current.CancellationToken
        );
        Assert.Equal(1024, memory.Usage().LimitBytes);
        Assert.Equal(512, memory.Usage(AudioMemoryCategory.Analysis).LimitBytes);
        Assert.Equal(long.MaxValue, separate.Usage().LimitBytes);
        memory.Dispose();
        Assert.Throws<ObjectDisposedException>(() => memory.Usage());
        Assert.Throws<ObjectDisposedException>(() => memory.Samples);
        Assert.Throws<ObjectDisposedException>(() => memory.SetLimit(1));
    }
}
