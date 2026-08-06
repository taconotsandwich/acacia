// A C# script with no game logic whose only job is to be observable from a test
// that also runs a native Rust script on the same node: it counts its own ticks
// into a public field the play snapshot reports back, and moves its transform so
// the effect is visible in two independent places. Namespaceless so the simple
// class name is its field-map name.

using System.Numerics;
using Acacia.Engine;

public sealed partial class ManagedTicker : AcaciaScript3D, IUpdate
{
    /// One per Update, so a snapshot after N frames reads exactly N.
    public int Ticks = 0;

    /// Advances with Ticks, so the managed effect also shows up in the transform.
    public float X = 0f;

    public void Update()
    {
        Ticks++;
        X += 1f;
        Transform3D.LocalPosition = new Vector3(X, 0f, 0f);
    }
}
