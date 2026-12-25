using System.Text;
using Acacia.Engine;

namespace ScriptTestAssembly;

public sealed partial class FieldBoundaryProbe : AcaciaScript, IAwake
{
    public int Health = 5;
    public float Speed = 1.25f;
    public string Label = "fixture-default";

    private const uint FieldEvidenceMagic = 0x4143_4630u;

    public void Awake()
    {
        // Play loads this assembly from bytes, which leaves it no location. The engine beside it
        // comes from its file.
        string? assemblyDir = Path.GetDirectoryName(typeof(AcaciaScript).Assembly.Location);
        if (string.IsNullOrEmpty(assemblyDir))
            return;
        string targetFile = Path.Combine(assemblyDir, "field_boundary_probe_target.txt");
        if (!File.Exists(targetFile))
            return;
        string evidencePath = File.ReadAllText(targetFile).Trim();
        if (string.IsNullOrEmpty(evidencePath))
            return;
        byte[] labelBytes = Encoding.UTF8.GetBytes(Label);
        using FileStream stream = new(
            evidencePath,
            FileMode.Create,
            FileAccess.Write,
            FileShare.Read);
        using BinaryWriter writer = new(stream, Encoding.UTF8, leaveOpen: true);
        writer.Write(FieldEvidenceMagic);
        writer.Write(Health);
        writer.Write(BitConverter.SingleToInt32Bits(Speed));
        writer.Write(labelBytes.Length);
        writer.Write(labelBytes);
        writer.Flush();
        stream.Flush(flushToDisk: true);
    }
}
