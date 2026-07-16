using Acacia.Engine;
using System.Numerics;

namespace ScriptTestAssembly;

public partial class PlayerMover : AcaciaScript3D, IStart, IUpdate
{
    public float Speed = 10.0f;

    public void Start()
    {
    }

    public void Update()
    {
        var pos = Transform3D.LocalPosition;
        pos.X += Speed * Time.DeltaTime;
        Transform3D.LocalPosition = pos;
    }
}
