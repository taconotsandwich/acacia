using System;
using System.Collections.Generic;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class InputSchemeBatchTests
{
    [Fact]
    public void SchemeNoneMatchesDefaultAndEmptyNativeNames()
    {
        Assert.Equal(ControlScheme.None, default(ControlScheme));
        Assert.Equal(ControlScheme.None, new ControlScheme(string.Empty));
        Assert.Equal(string.Empty, ControlScheme.None.Name);
    }

    [Fact]
    public void UnsubscribingDuringAnOrderedBatchIsSafe()
    {
        SchemeChangedDispatcher.ResetForPlayExit();
        var calls = new List<string>();
        Action<ControlSchemeChanged> first = null!;
        first = change =>
        {
            calls.Add("first:" + change.Current.Name);
            SchemeChangedDispatcher.Unregister(first);
        };
        Action<ControlSchemeChanged> second = change => calls.Add("second:" + change.Current.Name);
        SchemeChangedDispatcher.Register(first);
        SchemeChangedDispatcher.Register(second);
        try
        {
            SchemeChangedDispatcher.DispatchBatch(new[]
            {
                new ControlSchemeChanged(ControlScheme.None, new ControlScheme("KeyboardMouse")),
                new ControlSchemeChanged(new ControlScheme("KeyboardMouse"), new ControlScheme("Gamepad")),
            });
            Assert.Equal(new[] { "first:KeyboardMouse", "second:KeyboardMouse", "second:Gamepad" }, calls);
        }
        finally
        {
            SchemeChangedDispatcher.ResetForPlayExit();
        }
    }
}
