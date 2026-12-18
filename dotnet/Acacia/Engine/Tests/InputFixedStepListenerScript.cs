using System.Numerics;
using Acacia.Engine.Input;

namespace Acacia.Engine.Tests;

/// Records the Jump state of each fixed step it runs.
internal sealed partial class InputFixedStepListenerScript : AcaciaScript
{
    internal List<string> Steps { get; } = new();

    internal void OnStep(uint tick, InputButtonState jump, Vector2 move) =>
        Steps.Add(InputFixedStepTests.Describe(jump, move));
}
