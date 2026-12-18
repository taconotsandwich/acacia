using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputActionContextTests
{
    [Theory]
    [InlineData(InputValueKind.Button)]
    [InlineData(InputValueKind.Axis)]
    [InlineData(InputValueKind.Vector2)]
    [InlineData(InputValueKind.Vector3)]
    [InlineData(InputValueKind.Quaternion)]
    [InlineData(InputValueKind.Pose)]
    public void BuiltInCallbackAcceptsTheNativeEmptyPayloadSentinel(InputValueKind kind)
    {
        InputAction action = new(1UL, "Gameplay/Value", kind);
        foreach (ActionPhase phase in new[] { ActionPhase.Started, ActionPhase.Performed, ActionPhase.Canceled })
        {
            ActionEvent evt = new()
            {
                Phase = phase,
                ValueType = (byte)kind,
                ValueF0 = kind == InputValueKind.Quaternion ? 0f : 1f,
                ValueF3 = kind == InputValueKind.Quaternion ? 1f : 0f,
                ValueF6 = 1f,
                PayloadOffset = -1,
                PayloadLen = 0,
            };

            InputActionContext context = new(action, evt);

            Assert.Equal(kind, context.Value.Kind);
            Assert.Equal(phase, context.Phase);
        }
    }

    [Theory]
    [InlineData(-1, 1)]
    [InlineData(0, -1)]
    [InlineData(2, 1)]
    [InlineData(1, 2)]
    public void NonemptyPayloadStillRequiresAValidRange(int offset, int length)
    {
        InputAction action = new(1UL, "Gameplay/Jump", InputValueKind.Button);
        ActionEvent evt = new()
        {
            Phase = ActionPhase.Started,
            ValueType = (byte)InputValueKind.Button,
            PayloadOffset = offset,
            PayloadLen = length,
        };

        Assert.Throws<ArgumentOutOfRangeException>(() => new InputActionContext(action, evt, new byte[1]));
    }
}
