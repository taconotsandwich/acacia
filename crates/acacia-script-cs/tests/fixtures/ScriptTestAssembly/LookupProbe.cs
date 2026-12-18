using Acacia.Engine;
using Acacia.Engine.Physics3D;

namespace ScriptTestAssembly;

public class LookupProbe : AcaciaScript, IStart
{
    public static int Flags;

    public void Start()
    {
        Flags = 0;

        if (Node.TryGet<LookupTarget>(out var viaTryGet) && viaTryGet != null)
            Flags |= 1;

        var viaGet = Node.Get<LookupTarget>();
        if (viaGet != null)
            Flags |= 2;

        try
        {
            var viaRequire = Node.Require<LookupTarget>();
            if (viaRequire != null)
                Flags |= 4;

            if (ReferenceEquals(viaTryGet, viaGet) && ReferenceEquals(viaGet, viaRequire))
                Flags |= 8;
        }
        catch
        {
            Flags |= 16;
        }

        if (TryGet<LookupTarget>(out var viaComponent) && ReferenceEquals(viaTryGet, viaComponent))
            Flags |= 32;

        if (Node.TryGet<Rigidbody3D>(out var rigidbody) && rigidbody != null)
            Flags |= 64;
    }
}
