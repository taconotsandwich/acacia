using System.Text.Json;
using Acacia.Engine.Input;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputRumbleTests : IDisposable
{
    private readonly NativeInputWorld _world = NativeInputWorld.Install();

    private readonly record struct Call(uint Device, float Low, float High, float Duration, bool Stopped);

    public InputRumbleTests()
    {
        _world.DeviceFrame(
            """{"devices":[{"id":7,"layout":"Gamepad","name":"First"},"""
                + """{"id":9,"layout":"TestPad","name":"Second"},{"id":11,"layout":"Gamepad","name":"Third"}]}"""
        );
    }

    public void Dispose() => _world.Dispose();

    private Call[] Calls() => JsonSerializer.Deserialize<Call[]>(_world.HapticCallsJson())!;

    [Fact]
    public void RumbleReachesEveryPairedPad()
    {
        var user = Input.Input.PrimaryUser;
        user.Rumble(0.25f, 0.75f, TimeSpan.FromMilliseconds(500));
        Assert.Empty(Calls());
        user.Pair(Input.Input.Devices[0]);
        user.Pair(Input.Input.Devices[1]);
        var other = Input.Input.AddUser();
        other.Pair(Input.Input.Devices[2]);
        user.Rumble(0.25f, 0.75f, TimeSpan.FromMilliseconds(500));
        Assert.Equal(new uint[] { 7, 9 }, Calls().Select(call => call.Device).Order().ToArray());
        Assert.All(Calls(), call =>
        {
            Assert.Equal(0.25f, call.Low);
            Assert.Equal(0.75f, call.High);
            Assert.Equal(0.5f, call.Duration);
            Assert.False(call.Stopped);
        });
        user.StopRumble();
        Assert.Equal(
            new uint[] { 7, 9 },
            Calls().Where(call => call.Stopped).Select(call => call.Device).Order().ToArray()
        );
        Assert.DoesNotContain(Calls(), call => call.Device == 11);
    }

    [Fact]
    public void RumbleValidatesArgumentsBeforeReachingTheProvider()
    {
        var user = Input.Input.PrimaryUser;
        user.Pair(Input.Input.Devices[0]);
        foreach (float invalid in new[] { -0.1f, 1.1f, float.NaN, float.PositiveInfinity })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => user.Rumble(invalid, 0.5f, TimeSpan.Zero));
            Assert.Throws<ArgumentOutOfRangeException>(() => user.Rumble(0.5f, invalid, TimeSpan.Zero));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => user.Rumble(0, 0, TimeSpan.FromSeconds(-1)));
        Assert.Throws<InvalidOperationException>(() => default(InputUser).Rumble(0, 0, TimeSpan.Zero));
        Assert.Empty(Calls());
    }

    [Fact]
    public void ChangingDeviceOwnershipStopsThePreviousUsersRumble()
    {
        var user = Input.Input.PrimaryUser;
        var device = Input.Input.Devices[0];
        user.Pair(device);
        user.Rumble(1, 1, TimeSpan.FromSeconds(10));
        var next = Input.Input.AddUser();
        next.Pair(device);
        Assert.True(Calls()[^1].Stopped);
        next.Rumble(0.5f, 0.5f, TimeSpan.FromSeconds(1));
        int before = Calls().Length;
        user.Unpair(device);
        Assert.Equal(before, Calls().Length);
        next.Unpair(device);
        Assert.True(Calls()[^1].Stopped);
        next.Pair(device);
        next.Rumble(0.5f, 0.5f, TimeSpan.FromSeconds(1));
        Input.Input.RemoveUser(next);
        Assert.True(Calls()[^1].Stopped);
        Assert.Throws<InvalidOperationException>(() => next.StopRumble());
    }
}
