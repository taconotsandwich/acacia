using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Physics3D;

namespace ScriptTestAssembly;

/// <summary>
/// Sets its node's Rigidbody3D on Start, before the physics body exists, and
/// records what it reads before and after each write.
/// </summary>
public class RigidbodyProbe : AcaciaScript, IStart
{
    public const int Finished = 1;
    public const int Threw = 2;

    public static int Flags;
    public static float[] Values = new float[14];
    public static string Error = "";

    public static void Reset()
    {
        Flags = 0;
        Values = new float[14];
        Error = "";
    }

    public void Start()
    {
        Reset();
        try
        {
            var body = Node.Require<Rigidbody3D>();
            body.LinearVelocity.CopyTo(Values, 0);
            body.AngularVelocity.CopyTo(Values, 3);

            body.GravityScale = 0.5f;
            body.LinearDamping = 0.25f;
            body.LinearVelocity = new Vector3(1f, 2f, 3f);
            body.AngularVelocity = new Vector3(0f, 4f, 0f);

            Values[6] = body.GravityScale;
            Values[7] = body.LinearDamping;
            body.LinearVelocity.CopyTo(Values, 8);
            body.AngularVelocity.CopyTo(Values, 11);
            Flags |= Finished;
        }
        catch (Exception e)
        {
            Flags |= Threw;
            Error = $"{e.GetType().Name}: {e.Message}";
        }
    }
}
