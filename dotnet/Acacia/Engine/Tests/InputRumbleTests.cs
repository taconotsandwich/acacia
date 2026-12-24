using System.Text.Json;
using Acacia.Engine.Curves;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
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
    public void TheRumbleSettingScalesEveryRumbleAndSilencesItWhileOff()
    {
        var user = Input.Input.PrimaryUser;
        user.Pair(Input.Input.Devices[0]);
        Assert.True(Input.Input.RumbleEnabled);
        Assert.Equal(1f, Input.Input.RumbleStrength);
        foreach (float invalid in new[] { -0.25f, 1.5f, float.NaN })
            Assert.Throws<ArgumentOutOfRangeException>(() => Input.Input.RumbleStrength = invalid);
        Input.Input.RumbleStrength = 0.5f;
        Assert.Equal(0.5f, Input.Input.RumbleStrength);
        user.Rumble(1, 0.5f, TimeSpan.FromMilliseconds(500));
        Assert.Equal(new Call(7, 0.5f, 0.25f, 0.5f, false), Calls()[^1]);

        Input.Input.RumbleEnabled = false;
        Assert.False(Input.Input.RumbleEnabled);
        Assert.True(Calls()[^1].Stopped);
        int stopped = Calls().Length;
        user.Rumble(1, 1, TimeSpan.FromSeconds(1));
        Assert.Throws<ArgumentOutOfRangeException>(() => user.Rumble(2, 0, TimeSpan.Zero));
        Assert.Equal(stopped, Calls().Length);

        Input.Input.RumbleEnabled = true;
        user.Rumble(1, 1, TimeSpan.FromSeconds(1));
        Assert.Equal(new Call(7, 0.5f, 0.5f, 1f, false), Calls()[^1]);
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

    private JsonElement[] Outputs()
    {
        using var log = JsonDocument.Parse(_world.HapticCallsJson());
        return log.RootElement.EnumerateArray().Select(call => call.Clone()).ToArray();
    }

    [Fact]
    public void TriggerMotorsEffectsAndLightBarReachThePairedPads()
    {
        var user = Input.Input.PrimaryUser;
        user.Pair(Input.Input.Devices[0]);
        user.RumbleTriggers(0.5f, 1f, TimeSpan.FromMilliseconds(250));
        user.SetTriggerEffect(GamepadTrigger.Right, new InputTriggerEffect.Weapon(0.25f, 0.75f, 0.5f));
        user.SetTriggerEffect(GamepadTrigger.Left, new InputTriggerEffect.Vibration(0.5f, 0.75f, 40f));
        user.SetTriggerEffect(GamepadTrigger.Left, new InputTriggerEffect.Resistance(0.25f, 1f));
        user.SetTriggerEffect(GamepadTrigger.Right, new InputTriggerEffect.Off());
        user.SetLightBarColor(new Color(0f, 0.5f, 1f));
        var calls = Outputs();
        Assert.Equal(
            ["Triggers", "TriggerEffect", "TriggerEffect", "TriggerEffect", "TriggerEffect", "LightBar"],
            calls.Select(call => call.GetProperty("Output").GetString())
        );
        Assert.All(calls, call => Assert.Equal(7u, call.GetProperty("Device").GetUInt32()));
        Assert.Equal(0.5f, calls[0].GetProperty("Low").GetSingle());
        Assert.Equal(1f, calls[0].GetProperty("High").GetSingle());
        Assert.Equal(0.25f, calls[0].GetProperty("Duration").GetSingle());
        Assert.Equal(
            ["Right", "Left", "Left", "Right"],
            calls[1..5].Select(call => call.GetProperty("Trigger").GetString())
        );
        var weapon = calls[1].GetProperty("Effect").GetProperty("Weapon");
        Assert.Equal(0.25f, weapon.GetProperty("start").GetSingle());
        Assert.Equal(0.75f, weapon.GetProperty("end").GetSingle());
        Assert.Equal(0.5f, weapon.GetProperty("strength").GetSingle());
        var vibration = calls[2].GetProperty("Effect").GetProperty("Vibration");
        Assert.Equal(0.5f, vibration.GetProperty("start").GetSingle());
        Assert.Equal(0.75f, vibration.GetProperty("amplitude").GetSingle());
        Assert.Equal(40f, vibration.GetProperty("frequency").GetSingle());
        var resistance = calls[3].GetProperty("Effect").GetProperty("Resistance");
        Assert.Equal(0.25f, resistance.GetProperty("start").GetSingle());
        Assert.Equal(1f, resistance.GetProperty("strength").GetSingle());
        Assert.Equal("Off", calls[4].GetProperty("Effect").GetString());
        Assert.Equal(
            [0f, 0.5f, 1f],
            calls[5].GetProperty("Color").EnumerateArray().Select(channel => channel.GetSingle())
        );
    }

    [Fact]
    public void TriggerAndLightBarCallsValidateBeforeReachingTheProvider()
    {
        var user = Input.Input.PrimaryUser;
        user.Pair(Input.Input.Devices[0]);
        foreach (float invalid in new[] { -0.1f, 1.1f, float.NaN })
        {
            Assert.Throws<ArgumentOutOfRangeException>(() => user.RumbleTriggers(invalid, 0.5f, TimeSpan.Zero));
            Assert.Throws<ArgumentOutOfRangeException>(() => user.RumbleTriggers(0.5f, invalid, TimeSpan.Zero));
        }
        Assert.Throws<ArgumentOutOfRangeException>(() => user.RumbleTriggers(0, 0, TimeSpan.FromSeconds(-1)));
        InputTriggerEffect[] invalidEffects =
        [
            new InputTriggerEffect.Weapon(0.75f, 0.25f, 0.5f),
            new InputTriggerEffect.Resistance(1.5f, 0.5f),
            new InputTriggerEffect.Vibration(0.5f, 0.5f, 0f),
        ];
        foreach (var effect in invalidEffects)
            Assert.Throws<ArgumentOutOfRangeException>(() => user.SetTriggerEffect(GamepadTrigger.Left, effect));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            user.SetTriggerEffect((GamepadTrigger)9, new InputTriggerEffect.Off())
        );
        Assert.Throws<ArgumentNullException>(() => user.SetTriggerEffect(GamepadTrigger.Left, null!));
        Assert.Throws<InvalidOperationException>(() => default(InputUser).SetLightBarColor(new Color(1f, 1f, 1f)));
        Assert.Throws<InvalidOperationException>(() => default(InputUser).RumbleTriggers(0, 0, TimeSpan.Zero));
        Assert.Empty(Calls());
    }

    [Fact]
    public void RumbleCurvesPlayAtEachPollUntilTheirLastKey()
    {
        var user = Input.Input.PrimaryUser;
        user.Pair(Input.Input.Devices[0]);
        var low = new Curve<float>(
            [new CurveKey<float>(0f, 1f), new CurveKey<float>(0.025f, 0.5f), new CurveKey<float>(0.04f, 0.25f)],
            CurveInterpolation.Step
        );
        var high = new Curve<float>([new CurveKey<float>(0f, 0.25f)], CurveInterpolation.Step);
        user.Rumble(low, high);
        for (int poll = 0; poll < 3; poll++)
            _world.PollProviders();
        Assert.Equal([1f, 1f, 0.5f, 0f], Calls().Select(call => call.Low));
        Assert.All(Calls()[..3], call => Assert.Equal(0.25f, call.High));
        Assert.True(Calls()[^1].Stopped);

        user.Rumble(low, high);
        user.StopRumble();
        int before = Calls().Length;
        _world.PollProviders();
        Assert.Equal(before, Calls().Length);

        var loud = new Curve<float>([new CurveKey<float>(0f, 1.5f)], CurveInterpolation.Step);
        Assert.Throws<ArgumentOutOfRangeException>(() => user.Rumble(loud, high));
        Assert.Throws<ArgumentNullException>(() => user.Rumble(null!, high));
        Assert.Throws<InvalidOperationException>(() => default(InputUser).Rumble(low, high));
        Assert.Equal(before, Calls().Length);
    }
}
