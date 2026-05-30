using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine.Cinemachine;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Regression snapshot (Snapshot #1): a 120-frame position trace of a priority blend
/// from VCam A to VCam B using <see cref="Ease.OutBack"/>. The expected arrays below
/// are hardcoded literals captured from the implementation, locking the easing curve
/// shape (including the OutBack overshoot past the target and settle-back) against
/// future code changes. The trace is produced via the pure
/// <see cref="BlendStateMachine"/> so it needs no running App.
/// </summary>
public class BlendTraceSnapshotTests
{
    private static CameraState State(Vector3 p) => new CameraState
    {
        Position = p,
        Rotation = Quaternion.Identity,
        FieldOfView = 60f,
        NearClip = 0.1f,
        FarClip = 1000f,
        RawPosition = p,
        RawRotation = Quaternion.Identity,
    };

    [Fact]
    public void PriorityBlend_OutBack_120FramePositionTrace_MatchesSnapshot()
    {
        var a = new Vector3(0f, 0f, 0f);
        var b = new Vector3(10f, 5f, -3f);
        const float duration = 2.0f;
        const float dt = 1f / 60f;
        const Ease ease = Ease.OutBack;

        var sm = new BlendStateMachine();
        // Frame 0: first activation snaps to A with no blend.
        sm.SetTarget(State(a), duration, ease);

        var xs = new List<float>(120);
        var ys = new List<float>(120);
        var zs = new List<float>(120);

        xs.Add(sm.Output.Position.X);
        ys.Add(sm.Output.Position.Y);
        zs.Add(sm.Output.Position.Z);

        // A priority change to B starts the blend; advance for the remaining frames.
        sm.SetTarget(State(b), duration, ease);
        for (int i = 1; i < 120; i++)
        {
            var s = sm.Advance(dt);
            xs.Add(s.Position.X);
            ys.Add(s.Position.Y);
            zs.Add(s.Position.Z);
        }

        Assert.Equal(120, xs.Count);
        AssertTrace(ExpectedX, xs);
        AssertTrace(ExpectedY, ys);
        AssertTrace(ExpectedZ, zs);
    }

    private static void AssertTrace(float[] expected, List<float> actual)
    {
        Assert.Equal(expected.Length, actual.Count);
        for (int i = 0; i < expected.Length; i++)
        {
            Assert.Equal(expected[i], actual[i], 4);
        }
    }

    private static readonly float[] ExpectedX = new float[]
    {
        0f, 0.387367f, 0.7659352f, 1.1357975f, 1.497047f, 1.8497801f,
        2.19409f, 2.530067f, 2.8578067f, 3.1774044f, 3.488952f, 3.7925482f,
        4.08828f, 4.3762455f, 4.6565366f, 4.929247f, 5.1944695f, 5.452303f,
        5.70284f, 5.946168f, 6.1823854f, 6.411588f, 6.6338644f, 6.849313f,
        7.0580235f, 7.2600937f, 7.455616f, 7.644683f, 7.8273916f, 8.003832f,
        8.174099f, 8.338287f, 8.4964905f, 8.648802f, 8.795315f, 8.936125f,
        9.071323f, 9.201008f, 9.325268f, 9.4442f, 9.557897f, 9.666453f,
        9.769961f, 9.868518f, 9.9622135f, 10.051144f, 10.135401f, 10.21508f,
        10.290275f, 10.36108f, 10.4275875f, 10.489892f, 10.548087f, 10.602266f,
        10.652525f, 10.698956f, 10.741653f, 10.780708f, 10.816219f, 10.848275f,
        10.876975f, 10.902409f, 10.924671f, 10.943856f, 10.960058f, 10.973369f,
        10.983885f, 10.991697f, 10.996903f, 10.999594f, 10.999865f, 10.997807f,
        10.993517f, 10.987087f, 10.978613f, 10.968185f, 10.955901f, 10.941854f,
        10.926133f, 10.908838f, 10.890059f, 10.869893f, 10.848432f, 10.8257675f,
        10.801996f, 10.777211f, 10.751507f, 10.724976f, 10.697714f, 10.669813f,
        10.641367f, 10.61247f, 10.583216f, 10.553699f, 10.5240135f, 10.494251f,
        10.464507f, 10.4348755f, 10.405449f, 10.376322f, 10.3475895f, 10.319344f,
        10.291679f, 10.2646885f, 10.238467f, 10.213108f, 10.188705f, 10.165352f,
        10.143143f, 10.122173f, 10.102531f, 10.084318f, 10.067623f, 10.052539f,
        10.039164f, 10.027588f, 10.017906f, 10.010214f, 10.0046015f, 10.001165f,
    };

    private static readonly float[] ExpectedY = new float[]
    {
        0f, 0.1936835f, 0.3829676f, 0.56789875f, 0.7485235f, 0.92489004f,
        1.097045f, 1.2650335f, 1.4289033f, 1.5887022f, 1.744476f, 1.8962741f,
        2.04414f, 2.1881227f, 2.3282683f, 2.4646235f, 2.5972347f, 2.7261515f,
        2.85142f, 2.973084f, 3.0911927f, 3.205794f, 3.3169322f, 3.4246564f,
        3.5290117f, 3.6300468f, 3.727808f, 3.8223414f, 3.9136958f, 4.001916f,
        4.0870495f, 4.1691437f, 4.2482452f, 4.324401f, 4.3976574f, 4.4680624f,
        4.5356617f, 4.600504f, 4.662634f, 4.7221f, 4.7789483f, 4.8332267f,
        4.8849807f, 4.934259f, 4.9811068f, 5.025572f, 5.0677004f, 5.10754f,
        5.1451373f, 5.18054f, 5.2137938f, 5.244946f, 5.2740436f, 5.301133f,
        5.3262625f, 5.349478f, 5.3708267f, 5.390354f, 5.4081097f, 5.4241376f,
        5.4384875f, 5.4512043f, 5.4623356f, 5.471928f, 5.480029f, 5.4866843f,
        5.4919424f, 5.4958487f, 5.4984517f, 5.499797f, 5.4999323f, 5.4989033f,
        5.4967585f, 5.4935436f, 5.4893064f, 5.4840927f, 5.4779506f, 5.470927f,
        5.4630666f, 5.454419f, 5.4450297f, 5.4349465f, 5.424216f, 5.4128838f,
        5.400998f, 5.3886056f, 5.3757534f, 5.362488f, 5.348857f, 5.3349066f,
        5.3206835f, 5.306235f, 5.291608f, 5.2768493f, 5.2620068f, 5.2471256f,
        5.2322536f, 5.2174377f, 5.2027245f, 5.188161f, 5.1737947f, 5.159672f,
        5.1458397f, 5.1323442f, 5.1192336f, 5.106554f, 5.0943527f, 5.082676f,
        5.0715714f, 5.0610867f, 5.0512657f, 5.042159f, 5.0338116f, 5.0262694f,
        5.019582f, 5.013794f, 5.008953f, 5.005107f, 5.0023007f, 5.0005827f,
    };

    private static readonly float[] ExpectedZ = new float[]
    {
        0f, -0.1162101f, -0.22978055f, -0.34073925f, -0.44911408f, -0.554934f,
        -0.65822697f, -0.7590201f, -0.857342f, -0.9532213f, -1.0466856f, -1.1377645f,
        -1.2264841f, -1.3128737f, -1.396961f, -1.4787741f, -1.5583409f, -1.6356908f,
        -1.710852f, -1.7838503f, -1.8547157f, -1.9234765f, -1.9901594f, -2.0547938f,
        -2.1174068f, -2.178028f, -2.2366848f, -2.293405f, -2.3482175f, -2.4011497f,
        -2.4522297f, -2.501486f, -2.548947f, -2.5946405f, -2.6385944f, -2.6808374f,
        -2.721397f, -2.7603023f, -2.7975802f, -2.83326f, -2.8673692f, -2.8999362f,
        -2.9309883f, -2.9605553f, -2.988664f, -3.015343f, -3.04062f, -3.064524f,
        -3.0870824f, -3.108324f, -3.128276f, -3.1469674f, -3.1644263f, -3.18068f,
        -3.1957576f, -3.2096865f, -3.222496f, -3.2342126f, -3.2448657f, -3.2544827f,
        -3.2630925f, -3.2707224f, -3.2774012f, -3.2831569f, -3.2880173f, -3.2920108f,
        -3.2951653f, -3.2975092f, -3.2990708f, -3.2998781f, -3.2999592f, -3.2993422f,
        -3.298055f, -3.2961264f, -3.2935839f, -3.2904558f, -3.2867703f, -3.282556f,
        -3.2778401f, -3.2726517f, -3.2670178f, -3.2609677f, -3.2545295f, -3.2477303f,
        -3.2405987f, -3.2331634f, -3.2254522f, -3.2174928f, -3.2093143f, -3.200944f,
        -3.1924102f, -3.183741f, -3.174965f, -3.1661096f, -3.157204f, -3.1482754f,
        -3.1393523f, -3.1304626f, -3.1216345f, -3.1128967f, -3.1042767f, -3.0958033f,
        -3.0875037f, -3.0794067f, -3.0715404f, -3.0639324f, -3.0566118f, -3.0496054f,
        -3.042943f, -3.0366518f, -3.0307596f, -3.0252953f, -3.0202868f, -3.0157619f,
        -3.0117493f, -3.0082762f, -3.005372f, -3.0030642f, -3.0013804f, -3.0003498f,
    };
}
