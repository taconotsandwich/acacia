using Acacia.Engine.Persistence;

namespace Acacia.Engine.Tests;

[Serializable, Options]
internal sealed class GoldenOptions
{
    public float masterVolume = 1f;
    public string quality = "high";
}
