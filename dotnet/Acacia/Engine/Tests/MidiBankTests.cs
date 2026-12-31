using System.Text;
using Acacia.Engine.Audio;
using Xunit;

namespace Acacia.Engine.Tests;

public class MidiBankTests
{
    private static MidiInstrument Instrument() => new() { Regions = [new MidiRegion()] };

    [Fact]
    public void CreationCopiesDefinitionsAndReturnedSamplesOutliveBothBankAndSource()
    {
        using var memory = AudioMemory.Create();
        using var source = AudioClipAsset.Buffered([0.25f, -0.25f, 0.5f, -0.5f], channels: 1);
        var original = source.Asset;
        MidiRegion[] regions =
        [
            new()
            {
                SampleOptions = new()
                {
                    RootKey = 64,
                    FineTuneCents = -13,
                    GainDb = -3,
                    LoopRegion = new(1, 3),
                },
            },
        ];
        MidiInstrument[] instruments =
        [
            new()
            {
                Name = "琴",
                Bank = 129,
                Program = 7,
                Regions = regions,
            },
        ];
        using var bank = MidiSampleBank.Create(
            memory,
            [original, original],
            instruments,
            new MidiBankOptions { MaxDecodedBytes = 16 }
        );
        source.Dispose();
        regions[0] = new() { Sample = 99 };
        instruments[0] = Instrument();
        Assert.Equal(new MidiBankInfo(16, 2, 1), bank.Info);
        var stored = bank.GetInstrument(0);
        Assert.Equal("琴", stored.Name);
        Assert.Equal((ushort)129, stored.Bank);
        Assert.Equal((byte)7, stored.Program);
        Assert.False(stored.Drums);
        Assert.Equal(
            new MidiSampleOptions
            {
                RootKey = 64,
                FineTuneCents = -13,
                GainDb = -3,
                LoopRegion = new(1, 3),
            },
            Assert.Single(stored.Regions).SampleOptions
        );
        Assert.Null(stored.Regions[0].Articulation);
        Assert.Equal("琴", bank.FindInstrument(129, 7)!.Name);
        Assert.Null(bank.FindInstrument(129, 7, drums: true));
        using var retained = bank.GetSample(1);
        bank.Dispose();
        Assert.Equal(16ul, retained.Asset.SampleBytes);
        Assert.Throws<ObjectDisposedException>(() => bank.Info);
        Assert.Throws<ObjectDisposedException>(() => bank.GetSample(0));
        Assert.Throws<ObjectDisposedException>(() => bank.GetInstrument(0));
        Assert.Throws<ObjectDisposedException>(() => bank.FindInstrument(0, 0));
        Assert.Throws<InvalidOperationException>(() => MidiSampleBank.Create(memory, [original], [Instrument()]));
    }

    [Fact]
    public void AllArticulationFieldsAndRegionOverridesRoundTripAcrossTheNativeLayout()
    {
        using var memory = AudioMemory.Create();
        using var source = AudioClipAsset.Buffered([0.5f], channels: 1);
        var articulation = new MidiArticulation
        {
            Amplitude = new()
            {
                AttackSeconds = 0.1f,
                DecaySeconds = 0.2f,
                Sustain = 0.7f,
                ReleaseSeconds = 0.3f,
                VelocityAttackCents = -1200,
                KeyDecayCents = 2400,
            },
            Pitch = new()
            {
                AttackSeconds = 0.4f,
                DecaySeconds = 0.5f,
                Sustain = 0.6f,
                ReleaseSeconds = 0.8f,
                VelocityAttackCents = 100,
                KeyDecayCents = -200,
            },
            PitchEnvelopeCents = 1200,
            KeyTracking = false,
            Pan = -0.75f,
            LfoHz = 6,
            LfoDelaySeconds = 0.2f,
            LfoPitchCents = 75,
            LfoGainDb = -4,
            ModWheelPitchCents = 125,
            ModWheelGainDb = -8,
        };
        articulation.Validate();
        var region = new MidiRegion
        {
            Keys = new(40, 80),
            Velocities = new(64, 127),
            KeyGroup = 3,
            SelfNonExclusive = true,
            Articulation = articulation,
        };
        using var bank = MidiSampleBank.Create(
            memory,
            [source.Asset],
            [
                new MidiInstrument
                {
                    Bank = 16383,
                    Program = 127,
                    Drums = true,
                    Articulation = articulation with { Pan = 0.5f },
                    Regions = [region, new MidiRegion()],
                },
            ]
        );
        var stored = bank.FindInstrument(16383, 127, drums: true)!;
        Assert.Equal(articulation with { Pan = 0.5f }, stored.Articulation);
        Assert.Equal(region, stored.Regions[0]);
        Assert.Null(stored.Regions[1].Articulation);
        Assert.True(stored.Regions[0].Keys.Contains(40));
        Assert.False(stored.Regions[0].Velocities.Contains(63));
    }

    [Fact]
    public void DlsLoadingOwnsBytesAndReturnsBankLocaleLoopAndSampleInformation()
    {
        using var memory = AudioMemory.Create();
        byte[] bytes = Dls();
        using var bank = MidiSampleBank.FromDls(memory, bytes);
        Array.Fill(bytes, (byte)0);
        Assert.Equal(new MidiBankInfo(16, 1, 1), bank.Info);
        var instrument = bank.FindInstrument(130, 7)!;
        Assert.Equal("test", instrument.Name);
        Assert.Equal(new MidiArticulation(), instrument.Articulation);
        var region = Assert.Single(instrument.Regions);
        Assert.Equal(new MidiKeyRange(), region.Keys);
        Assert.Equal(
            new MidiSampleOptions
            {
                RootKey = 57,
                FineTuneCents = 12,
                GainDb = -6,
                LoopRegion = new(1, 3),
            },
            region.SampleOptions
        );
        using var sample = bank.GetSample(0);
        bank.Dispose();
        Assert.Equal(16ul, sample.Asset.SampleBytes);
    }

    [Fact]
    public void DlsTruncationAndBudgetsAreRejected()
    {
        using var memory = AudioMemory.Create();
        byte[] bytes = Dls();
        for (int length = 0; length < bytes.Length; length++)
        {
            int count = length;
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                MidiSampleBank.FromDls(memory, bytes.AsSpan(0, count))
            );
        }
        Assert.Throws<InvalidOperationException>(() =>
            MidiSampleBank.FromDls(memory, bytes, new MidiBankOptions { MaxFileBytes = 12 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.FromDls(memory, bytes, new MidiBankOptions { MaxDecodedBytes = 15 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.FromDls(memory, bytes, new MidiBankOptions { MaxSamples = 0 })
        );
    }

    [Fact]
    public void CreationRejectsInvalidSamplesRegionsLocalesAndParameters()
    {
        using var memory = AudioMemory.Create();
        using var source = AudioClipAsset.Buffered([0.25f, -0.25f], channels: 1);
        using var surround = AudioClipAsset.Buffered([0, 0, 0, 0], channels: 4);
        using var empty = AudioClipAsset.Buffered([], channels: 1);
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [surround.Asset], [Instrument()])
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [empty.Asset], [Instrument()])
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [], [Instrument()])
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [source.Asset], [])
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [source.Asset], [new MidiInstrument()])
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(
                memory,
                [source.Asset],
                [Instrument() with { Regions = [new MidiRegion(), new MidiRegion()] }],
                new MidiBankOptions { MaxRegions = 1 }
            )
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [source.Asset], [Instrument()], new MidiBankOptions { MaxDecodedBytes = 4 })
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [source.Asset], [Instrument(), Instrument()])
        );
        foreach (
            var region in new[]
            {
                new MidiRegion { Sample = 1 },
                new MidiRegion { Keys = new(80, 40) },
                new MidiRegion { Velocities = new(0, 128) },
                new MidiRegion { SampleOptions = new() { LoopRegion = new(1, 2) } },
                new MidiRegion { SampleOptions = new() { RootKey = 128 } },
                new MidiRegion { Articulation = new MidiArticulation { Pan = float.NaN } },
            }
        )
            AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
                MidiSampleBank.Create(memory, [source.Asset], [Instrument() with { Regions = [region] }])
            );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            (new MidiArticulation { Amplitude = new() { Sustain = 2 } }).Validate()
        );
        AudioExceptionTests.Refused(AudioError.InvalidParameter, () =>
            MidiSampleBank.Create(memory, [source.Asset], [Instrument() with { Name = new string('琴', 1366) }])
        );
        using var bank = MidiSampleBank.Create(memory, [source.Asset], [Instrument()]);
        Assert.Throws<InvalidOperationException>(() => bank.GetInstrument(1));
        Assert.Throws<InvalidOperationException>(() => bank.GetSample(1));
        Assert.Throws<InvalidOperationException>(() => bank.FindInstrument(16384, 0));
        Assert.Throws<InvalidOperationException>(() => bank.FindInstrument(0, 128));
    }

    [Fact]
    public async Task ExplicitMemoryAdmitsWorkerLoadingAndRetainsExportedSamples()
    {
        using var memory = AudioMemory.Create();
        byte[] bytes = Dls();
        memory.SetLimit(0, AudioMemoryCategory.Dsp);
        AudioException refused = await Assert.ThrowsAsync<AudioException>(() =>
            Task.Run(() => MidiSampleBank.FromDls(memory, bytes), TestContext.Current.CancellationToken)
        );
        Assert.Equal(AudioError.MemoryBudget, refused.Error);
        using var source = AudioClipAsset.Buffered([0.25f, -0.25f], channels: 1);
        AudioExceptionTests.Refused(AudioError.MemoryBudget, () =>
            MidiSampleBank.Create(memory, [source.Asset], [Instrument()])
        );
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        memory.SetLimit(ulong.MaxValue, AudioMemoryCategory.Dsp);
        using var bank = await Task.Run(
            () => MidiSampleBank.FromDls(memory, bytes),
            TestContext.Current.CancellationToken
        );
        ulong bankStorage = memory.Usage(AudioMemoryCategory.Dsp).ReservedBytes;
        Assert.True(bankStorage > 0);
        Assert.Equal(16ul, memory.Samples.PcmBytes);
        using var exported = bank.GetSample(0);
        bank.Dispose();
        ulong sampleRecords = memory.Usage(AudioMemoryCategory.Dsp).ReservedBytes;
        Assert.True(sampleRecords > 0 && sampleRecords < bankStorage);
        Assert.Equal(16ul, memory.Samples.PcmBytes);
        Assert.Equal(16ul, exported.Asset.SampleBytes);
        exported.Dispose();
        Assert.Equal(0ul, memory.Usage().ReservedBytes);
        using var surviving = MidiSampleBank.FromDls(memory, bytes);
        memory.Dispose();
        Assert.Equal(new MidiBankInfo(16, 1, 1), surviving.Info);
        Assert.Throws<ObjectDisposedException>(() => MidiSampleBank.FromDls(memory, bytes));
        Assert.Throws<ObjectDisposedException>(() => MidiSampleBank.Create(memory, [source.Asset], [Instrument()]));
        Assert.Throws<ArgumentNullException>(() => MidiSampleBank.FromDls(null!, bytes));
        Assert.Throws<ArgumentNullException>(() => MidiSampleBank.Create(null!, [source.Asset], [Instrument()]));
    }

    private static byte[] Dls()
    {
        static byte[] Data(Action<BinaryWriter> write)
        {
            using var stream = new MemoryStream();
            using var writer = new BinaryWriter(stream);
            write(writer);
            return stream.ToArray();
        }
        static byte[] Chunk(string kind, byte[] data) =>
            Data(writer =>
            {
                writer.Write(Encoding.ASCII.GetBytes(kind));
                writer.Write((uint)data.Length);
                writer.Write(data);
                if (data.Length % 2 != 0)
                    writer.Write((byte)0);
            });
        static byte[] List(string kind, params byte[][] children) =>
            Chunk("LIST", [.. Encoding.ASCII.GetBytes(kind), .. children.SelectMany(child => child)]);
        byte[] format = Data(writer =>
        {
            writer.Write((ushort)1);
            writer.Write((ushort)1);
            writer.Write(48000u);
            writer.Write(48000u);
            writer.Write((ushort)1);
            writer.Write((ushort)8);
        });
        byte[] sample = Data(writer =>
        {
            writer.Write(20u);
            writer.Write((ushort)57);
            writer.Write((short)12);
            writer.Write(-6 * 655360);
            writer.Write(0u);
            writer.Write(1u);
            writer.Write(16u);
            writer.Write(0u);
            writer.Write(1u);
            writer.Write(3u);
        });
        byte[] header = Data(writer =>
        {
            writer.Write((ushort)0);
            writer.Write((ushort)127);
            writer.Write((ushort)0);
            writer.Write((ushort)127);
            writer.Write((ushort)0);
            writer.Write((ushort)0);
        });
        byte[] link = Data(writer =>
        {
            writer.Write(0u);
            writer.Write(1u);
            writer.Write(0u);
        });
        byte[] region = List("rgn ", Chunk("rgnh", header), Chunk("wlnk", link));
        byte[] instrument = List(
            "ins ",
            Chunk(
                "insh",
                Data(writer =>
                {
                    writer.Write(1u);
                    writer.Write(0x0102u);
                    writer.Write(7u);
                })
            ),
            List("INFO", Chunk("INAM", "test\0"u8.ToArray())),
            List("lrgn", region)
        );
        byte[] body =
        [
            .. "DLS "u8,
            .. Chunk("colh", BitConverter.GetBytes(1u)),
            .. Chunk(
                "ptbl",
                Data(writer =>
                {
                    writer.Write(8u);
                    writer.Write(1u);
                    writer.Write(0u);
                })
            ),
            .. List("lins", instrument),
            .. List(
                "wvpl",
                List("wave", Chunk("fmt ", format), Chunk("data", [0, 128, 255, 64]), Chunk("wsmp", sample))
            ),
        ];
        return Chunk("RIFF", body);
    }
}
