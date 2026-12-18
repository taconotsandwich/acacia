using Acacia.Engine;
using Acacia.Engine.Audio;
using Acacia.Testing;

internal static class ManagedPcmBuffer
{
    internal static void Check(TestContext test, AudioVoice background)
    {
        background.Pause();
        try {
            using var stream = Audio.PlayPcmStream(new AudioPcmStreamOptions { LatencyMs = 1 });
            Expect.Equal(48ul, stream.Status.CapacityFrames);
            Expect.Equal(40, stream.WriteInterleaved(Samples(0, 40)));
            Signal(Audio.Render(17), 0, 17);
            Expect.IsTrue(stream.TryResizeBuffer(96));
            Expect.IsFalse(stream.TryResizeBuffer(192));
            Expect.Equal(96ul, stream.Status.CapacityFrames);
            Expect.Equal(56, stream.WriteInterleaved(Samples(40, 96)));
            Signal(Audio.Render(40), 17, 57);
            Expect.IsFalse(stream.TryResizeBuffer(16));
            Signal(Audio.Render(31), 57, 88);
            Expect.IsTrue(stream.TryResizeBuffer(16));
            Expect.Equal(8, stream.WriteInterleaved(Samples(96, 104)));
            stream.Finish();
            float[] ending = Audio.Render(32);
            Signal(ending.AsSpan(0, 32), 88, 104);
            Expect.SequenceEqual(new float[32], ending.AsSpan(32).ToArray());
            AudioPcmStreamStatus status = stream.Status;
            Expect.Equal(16ul, status.CapacityFrames);
            Expect.Equal(1ul, status.Generation);
            Expect.Equal(104ul, status.Cursor!.Value.ConsumedFrames);
            Expect.Equal(0ul, status.UnderrunFrames);
            Expect.IsTrue(status.Finished && status.VoiceFinished);
            test.Observe("pcm_buffer_resize", new Dictionary<string, object?> {
                ["frames"] = 104, ["initial_capacity"] = 48,
                ["grown_capacity"] = 96, ["final_capacity"] = 16,
                ["pending_resize_backpressure"] = true, ["shrink_backpressure"] = true,
                ["generation_preserved"] = true, ["samples_preserved"] = true,
                ["underrun_frames"] = status.UnderrunFrames,
            });
        }
        finally {
            Audio.Render(256);
            background.Resume();
        }
    }

    private static float[] Samples(int start, int end)
    {
        var result = new float[(end - start) * 2];
        for (int frame = start; frame < end; frame++) {
            result[(frame - start) * 2] = frame / 1024f;
            result[(frame - start) * 2 + 1] = -frame / 512f;
        }
        return result;
    }

    private static void Signal(ReadOnlySpan<float> actual, int start, int end)
    {
        float[] expected = Samples(start, end);
        Expect.Equal(expected.Length, actual.Length);
        // PCM voices use the mixer's equal-power center pan on each channel.
        float gain = MathF.Sqrt(0.5f);
        for (int sample = 0; sample < actual.Length; sample++)
            Expect.Near(expected[sample] * gain, actual[sample], 0.00001);
    }
}
