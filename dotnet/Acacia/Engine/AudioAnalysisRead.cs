using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal static unsafe class AudioAnalysisRead
{
    internal delegate int BinsReader(ulong source, IntPtr header, IntPtr magnitudes, IntPtr phases, int capacity);
    internal delegate int HistogramReader(ulong source, IntPtr header, IntPtr counts, int capacity);

    internal static bool ReadSpectrum(ulong source, AudioSpectrumSnapshot snapshot, BinsReader read)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        FfiAudioSpectrumSnapshot header;
        int bins = ReadSpectrumInto(source, snapshot.Magnitudes, snapshot.Phases, &header, read);
        if (bins > snapshot.Magnitudes.Length || bins > snapshot.Phases.Length)
        {
            snapshot.Magnitudes = new float[bins];
            snapshot.Phases = new float[bins];
            bins = ReadSpectrumInto(source, snapshot.Magnitudes, snapshot.Phases, &header, read);
            if (bins > snapshot.Magnitudes.Length)
                throw new InvalidOperationException("Audio spectrum changed while being read.");
        }
        if (bins == 0)
            return false;
        if (bins < snapshot.Magnitudes.Length)
            snapshot.Magnitudes = snapshot.Magnitudes[..bins];
        if (bins < snapshot.Phases.Length)
            snapshot.Phases = snapshot.Phases[..bins];
        snapshot.SampleRate = header.SampleRate;
        snapshot.WindowSize = checked((int)header.WindowSize);
        snapshot.FirstBin = checked((int)header.FirstBin);
        snapshot.DspSample = header.DspSample;
        snapshot.Sequence = header.Sequence;
        snapshot.Rms = header.Rms;
        return true;
    }

    internal static bool ReadConstantQ(ulong source, AudioConstantQSnapshot snapshot, BinsReader read)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        FfiAudioConstantQSnapshot header;
        int bands = ReadConstantQInto(source, snapshot, &header, read);
        if (bands > snapshot.Magnitudes.Length || bands > snapshot.Phases.Length)
        {
            snapshot.Magnitudes = new float[bands];
            snapshot.Phases = new float[bands];
            bands = ReadConstantQInto(source, snapshot, &header, read);
            if (bands > snapshot.Magnitudes.Length)
                throw new InvalidOperationException("Audio constant-Q tap changed while being read.");
        }
        if (bands == 0)
            return false;
        if (bands < snapshot.Magnitudes.Length)
            snapshot.Magnitudes = snapshot.Magnitudes[..bands];
        if (bands < snapshot.Phases.Length)
            snapshot.Phases = snapshot.Phases[..bands];
        snapshot.MinHz = header.MinHz;
        snapshot.BandsPerOctave = checked((int)header.BandsPerOctave);
        snapshot.SampleRate = header.SampleRate;
        snapshot.WindowSize = checked((int)header.WindowSize);
        snapshot.DspSample = header.DspSample;
        snapshot.Sequence = header.Sequence;
        return true;
    }

    internal static bool ReadLoudnessHistogram(ulong source, AudioLoudnessHistogram histogram, HistogramReader read)
    {
        ArgumentNullException.ThrowIfNull(histogram);
        if (histogram.Counts.Length != AudioLoudnessHistogram.BinCount)
            histogram.Counts = new ulong[AudioLoudnessHistogram.BinCount];
        FfiAudioLoudnessSnapshot header;
        fixed (ulong* counts = histogram.Counts)
        {
            int result = read(source, (IntPtr)(&header), (IntPtr)counts, histogram.Counts.Length);
            if (result < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio loudness histogram read failed"));
            if (result == 0)
                return false;
            if (result != histogram.Counts.Length)
                throw new InvalidOperationException("Audio loudness histogram size differs from the managed API.");
        }
        histogram.Snapshot = Loudness(header);
        return true;
    }

    private static int ReadSpectrumInto(
        ulong source,
        float[] magnitudes,
        float[] phases,
        FfiAudioSpectrumSnapshot* header,
        BinsReader read
    )
    {
        fixed (float* data = magnitudes)
        fixed (float* phaseData = phases)
        {
            int bins = read(
                source,
                (IntPtr)header,
                (IntPtr)data,
                (IntPtr)phaseData,
                Math.Min(magnitudes.Length, phases.Length)
            );
            if (bins < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio spectrum read failed"));
            return bins;
        }
    }

    private static int ReadConstantQInto(
        ulong source,
        AudioConstantQSnapshot snapshot,
        FfiAudioConstantQSnapshot* header,
        BinsReader read
    )
    {
        fixed (float* magnitudes = snapshot.Magnitudes)
        fixed (float* phases = snapshot.Phases)
        {
            int bands = read(
                source,
                (IntPtr)header,
                (IntPtr)magnitudes,
                (IntPtr)phases,
                Math.Min(snapshot.Magnitudes.Length, snapshot.Phases.Length)
            );
            if (bands < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Audio constant-Q read failed"));
            return bands;
        }
    }

    internal static AudioLoudnessSnapshot Loudness(FfiAudioLoudnessSnapshot value) =>
        new(
            value.MomentaryLufs,
            value.ShortTermLufs,
            value.IntegratedLufs,
            value.MaxMomentaryLufs,
            value.MaxShortTermLufs,
            value.TruePeakDbtp,
            value.LoudnessRangeLu,
            value.Percentile10Lufs,
            value.Percentile95Lufs,
            value.SampleRate,
            value.DspSample,
            value.Sequence
        );
}
