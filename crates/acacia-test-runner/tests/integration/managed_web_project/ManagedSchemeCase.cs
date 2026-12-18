using Acacia.Engine;
using Acacia.Testing;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.Input;
using EngineClock = Acacia.Engine.Acacia;

public sealed class ManagedSchemeCase
{
    // The managed setter is internal to the engine, so the case binds the same bridge export.
    [DllImport("acacia_web_bridge", EntryPoint = "acacia_input_set_scheme")]
    private static extern int SetScheme(int user, IntPtr name, int length);

    [AcaciaTest(Fixture = "assets/worlds/counter.acacia", MaxFrames = 30, TimeoutMilliseconds = 120000, Tags = new[] { "managed", "web" })]
    public async Task DrainsEveryChangeFromOneFrame(TestContext test)
    {
        var delivered = new List<(long Frame, string Scheme)>();
        InputSchemeChangedHandler record = (in ControlSchemeChanged change) =>
            delivered.Add(((long)Time.FrameCount, change.Current.Name));
        Input.PrimaryUser.SchemeChanged += record;
        // Startup detection already selected the default scheme, one change on its own.
        await EngineClock.NextFrame();
        await EngineClock.NextFrame();
        Expect.Equal("KeyboardMouse", Input.PrimaryUser.Scheme.Name);
        delivered.Clear();

        Select("Gamepad");
        Select("Touch");
        Select("KeyboardMouse");
        await EngineClock.NextFrame();
        await EngineClock.NextFrame();

        Input.PrimaryUser.SchemeChanged -= record;
        Expect.Equal("Gamepad,Touch,KeyboardMouse", string.Join(",", delivered.Select(item => item.Scheme)));
        Expect.Equal(1, delivered.Select(item => item.Frame).Distinct().Count());
        test.Observe("records_in_one_drain", delivered.Count);
        Console.Error.WriteLine("managed scheme case reached the browser console");
    }

    private static void Select(string scheme)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(scheme);
        GCHandle pin = GCHandle.Alloc(utf8, GCHandleType.Pinned);
        try
        {
            Expect.Equal(0, SetScheme(0, pin.AddrOfPinnedObject(), utf8.Length));
        }
        finally
        {
            pin.Free();
        }
    }
}
