using System.Text;
using Acacia.Engine;

namespace AcaciaAcceptance.ManagedRuntime;

internal static class ManagedRuntimeEvidence
{
    private const string EvidencePathEnvironment =
        "ACACIA_ACCEPTANCE_MANAGED_EVIDENCE_PATH";

    private static string EvidencePath =>
        Environment.GetEnvironmentVariable(EvidencePathEnvironment)
        ?? throw new InvalidOperationException(
            $"managed acceptance requires {EvidencePathEnvironment}");

    internal static void AppendLifecycle(byte eventCode)
    {
        using FileStream stream = new(
            EvidencePath,
            FileMode.Append,
            FileAccess.Write,
            FileShare.Read);
        stream.WriteByte(eventCode);
        stream.Flush(flushToDisk: true);
    }

    private const uint FieldEvidenceMagic = 0x41434630u;

    internal static void WriteFields(int health, float speed, string label)
    {
        byte[] labelBytes = Encoding.UTF8.GetBytes(label);
        using FileStream stream = new(
            EvidencePath,
            FileMode.CreateNew,
            FileAccess.Write,
            FileShare.Read);
        using BinaryWriter writer = new(stream, Encoding.UTF8, leaveOpen: true);
        writer.Write(FieldEvidenceMagic);
        writer.Write(health);
        writer.Write(BitConverter.SingleToInt32Bits(speed));
        writer.Write(labelBytes.Length);
        writer.Write(labelBytes);
        writer.Flush();
        stream.Flush(flushToDisk: true);
    }
}

public sealed partial class LifecycleProbe :
    AcaciaScript,
    IAwake,
    IOnEnable,
    IStart,
    IUpdate,
    IOnDisable,
    IOnDestroy
{
    private static int _updateCount;

    public void Awake() => ManagedRuntimeEvidence.AppendLifecycle(1);

    public void OnEnable() => ManagedRuntimeEvidence.AppendLifecycle(2);

    public void Start() => ManagedRuntimeEvidence.AppendLifecycle(3);

    public void Update()
    {
        _updateCount++;
        ManagedRuntimeEvidence.AppendLifecycle((byte)(3 + _updateCount));
        if (_updateCount == 2)
            Node.Destroy();
    }

    public void OnDisable() => ManagedRuntimeEvidence.AppendLifecycle(6);

    public void OnDestroy() => ManagedRuntimeEvidence.AppendLifecycle(7);
}

public sealed partial class FieldBoundaryProbe : AcaciaScript, IAwake
{
    public int Health = 5;
    public float Speed = 1.25f;
    public string Label = "fixture-default";

    public void Awake()
    {
        ManagedRuntimeEvidence.WriteFields(Health, Speed, Label);
    }
}
