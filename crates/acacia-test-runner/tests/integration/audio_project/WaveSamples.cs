using Acacia.Testing;
using System.Text;

internal static class WaveSamples
{
    public static float[] ReadFloatStereo(string path, uint sampleRate)
    {
        using var stream = File.OpenRead(path);
        using var reader = new BinaryReader(stream, Encoding.ASCII);
        Expect.Equal("RIFF", Tag(reader));
        Expect.Equal(stream.Length - 8, (long)reader.ReadUInt32());
        Expect.Equal("WAVE", Tag(reader));
        bool formatSeen = false;
        float[]? samples = null;
        while (stream.Position < stream.Length) {
            Expect.IsTrue(stream.Length - stream.Position >= 8, "Truncated WAV chunk header");
            string tag = Tag(reader);
            uint length = reader.ReadUInt32();
            long end = checked(stream.Position + length);
            Expect.IsTrue(end <= stream.Length, "Truncated WAV chunk");
            if (tag == "fmt ") {
                Expect.IsTrue(!formatSeen && length >= 16);
                ushort format = reader.ReadUInt16();
                Expect.Equal((ushort)2, reader.ReadUInt16());
                Expect.Equal(sampleRate, reader.ReadUInt32());
                Expect.Equal(sampleRate * 8, reader.ReadUInt32());
                Expect.Equal((ushort)8, reader.ReadUInt16());
                Expect.Equal((ushort)32, reader.ReadUInt16());
                if (format == 0xfffe) {
                    Expect.IsTrue(length >= 40);
                    Expect.Equal((ushort)22, reader.ReadUInt16());
                    Expect.Equal((ushort)32, reader.ReadUInt16());
                    Expect.Equal(3u, reader.ReadUInt32());
                    Expect.Equal(new Guid("00000003-0000-0010-8000-00aa00389b71"),
                        new Guid(reader.ReadBytes(16)));
                } else {
                    Expect.Equal((ushort)3, format);
                }
                formatSeen = true;
            } else if (tag == "data") {
                Expect.IsTrue(formatSeen && samples is null);
                Expect.Equal(0u, length % 8);
                samples = new float[checked((int)(length / 4))];
                for (int index = 0; index < samples.Length; index++) samples[index] = reader.ReadSingle();
            }
            stream.Position = checked(end + (length & 1));
            Expect.IsTrue(stream.Position <= stream.Length, "Missing WAV chunk padding");
        }
        Expect.IsTrue(formatSeen && samples is not null, "Missing WAV format or PCM data");
        return samples!;
    }

    private static string Tag(BinaryReader reader) => Encoding.ASCII.GetString(reader.ReadBytes(4));
}
