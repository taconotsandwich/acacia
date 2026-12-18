using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputTraceTests
{
    [Fact]
    public void TraceReadersAreIndependentAndKeepPhaseOrder()
    {
        Assert.True(NativeInputWorld.IsAvailable);
        using NativeInputWorld world = NativeInputWorld.Install();
        InputUser user = Input.Input.PrimaryUser;
        world.InjectButton(user.Index, 17, ActionPhase.Started);
        world.InjectButton(user.Index, 17, ActionPhase.Performed);
        world.InjectButton(user.Index, 17, ActionPhase.Canceled);
        var shortRead = new InputIntent[1];
        Assert.Equal(3, user.ReadTrace(0, shortRead));
        var all = new InputIntent[3];
        Assert.Equal(3, user.ReadTrace(0, all));
        Assert.Equal(
            new[] { ActionPhase.Started, ActionPhase.Performed, ActionPhase.Canceled },
            all.Select(entry => entry.Phase)
        );
        Assert.True(all[0].Sequence < all[1].Sequence && all[1].Sequence < all[2].Sequence);
        Assert.Equal(all[0].Sequence, shortRead[0].Sequence);
        Assert.Equal(2, user.ReadTrace(shortRead[0].Sequence, Span<InputIntent>.Empty));
        Assert.Equal(0, user.ReadTrace(all[2].Sequence, all));
        Assert.All(all, entry => Assert.Null(entry.DeviceId));
        var history = new InputIntent[3];
        Assert.Equal(3, InputActionReads.ReadHistory(user.Index, 17, history, TimeSpan.FromSeconds(1)));
        Assert.Equal(all.Select(entry => entry.Sequence), history.Select(entry => entry.Sequence));
        Assert.Throws<InvalidOperationException>(() => default(InputUser).ReadTrace(0, Array.Empty<InputIntent>()));
    }

    [Fact]
    public void EventDeviceMetadataDistinguishesMaxIdFromNoDevice()
    {
        var raw = new IntentEntry
        {
            Phase = ActionPhase.Started,
            HasDevice = 1,
            DeviceId = uint.MaxValue,
            Sequence = 9,
        };
        var intent = new InputIntent(raw);
        Assert.Equal(uint.MaxValue, intent.DeviceId);
        Assert.Equal(9UL, intent.Sequence);
        raw.HasDevice = 0;
        Assert.Null(new InputIntent(raw).DeviceId);
        raw.HasDevice = 2;
        Assert.Throws<ArgumentOutOfRangeException>(() => new InputIntent(raw));
    }

    [Fact]
    public void EmptyPayloadSentinelAcceptsZeroByteCustomValuesAndRejectsInvalidRanges()
    {
        var raw = new IntentEntry
        {
            Phase = ActionPhase.Performed,
            ValueType = 255,
            CustomTypeId = 42,
            CustomSchemaHash = 99,
            PayloadOffset = -1,
            PayloadLen = 0,
        };
        var intent = new InputIntent(raw);
        Assert.True(intent.Value.TryGetCustom(42UL, 99UL, out ReadOnlyMemory<byte> payload));
        Assert.True(payload.IsEmpty);
        raw.PayloadLen = 1;
        Assert.Throws<ArgumentOutOfRangeException>(() => new InputIntent(raw));
        raw.PayloadLen = 0;
        raw.PayloadOffset = -2;
        Assert.Throws<ArgumentOutOfRangeException>(() => new InputIntent(raw));
    }
}
