using System.Numerics;
using Acacia.Engine;

namespace ScriptTestAssembly;

public partial class TeleportProbeScript : AcaciaScript3D, IUpdate
{
    public static bool Rejected;
    public static float ObservedLocalX;
    public static uint Calls;

    public void Update()
    {
        Calls++;
        Rejected = false;
        _ = Transform3D.LocalPosition;
        try
        {
            Transform3D.Teleport(new Vector3(10f, 0f, 0f), Quaternion.Identity, Vector3.One);
        }
        catch (InvalidOperationException error)
        {
            if (!error.Message.Contains("render motion snapshot is in use", StringComparison.Ordinal))
                throw;
            Rejected = true;
        }
        var position = Transform3D.LocalPosition;
        ObservedLocalX = position.X;
        position.X += 1f;
        Transform3D.LocalPosition = position;
    }
}
