using Acacia.Engine;
using Acacia.Testing;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Acacia.Engine.Audio;
using Acacia.Engine.Input;

internal static class AppleSession
{
    internal static async Task Check(TestContext test, AppleCapture capture, AudioVoiceMonitor voice)
    {
        Expect.IsTrue(OperatingSystem.IsIOS());
        int transitions = 0;
        string phase = "interruption";
        var losses = new List<(string Phase, string? Error, AudioSessionState State)>();
        var replacements = new List<string>();
        bool waitingForReplacement = false;
        using IDisposable lost = Audio.OnOutputDeviceFailed(() => {
            losses.Add((phase, Audio.OutputError, Audio.SessionState));
            waitingForReplacement = true;
        });
        using IDisposable changed = Audio.OnOutputDeviceChanged(() => {
            if (waitingForReplacement && Audio.OutputError is null
                && Audio.OutputFormat is { Backend: AudioBackend.Phase }) {
                replacements.Add(phase);
                waitingForReplacement = false;
            }
        });
        using IDisposable subscription = Audio.OnSessionStateChanged(change => {
            transitions++;
            test.Observe("session_transition", new Dictionary<string, object?> {
                ["state"] = change.State.ToString(), ["reason"] = change.Reason.ToString(),
                ["recovery"] = change.Recovery.ToString(), ["dsp_seconds"] = Audio.DspTime,
            });
        });
        double started = voice.Read().PlayedSeconds;
        try {
            foreach (bool paused in new[] { false, true }) {
                Audio.Paused = paused;
                Post("AVAudioSessionInterruptionNotification",
                    ("AVAudioSessionInterruptionTypeKey", 1), ("AVAudioSessionInterruptionOptionKey", 0));
                await Until(test, () => Audio.SessionState == AudioSessionState.Interrupted);
                RejectResume();
                await Frozen(test, capture);
                Post("AVAudioSessionInterruptionNotification",
                    ("AVAudioSessionInterruptionTypeKey", 0), ("AVAudioSessionInterruptionOptionKey", 0));
                await Until(test, () => Audio.SessionState == AudioSessionState.ResumeRequired);
                await Frozen(test, capture);
                await Resume(test, capture, paused);
            }
            Expect.Equal(0, losses.Count);
            Expect.Equal(0, replacements.Count);

            phase = "route_loss";
            Post("AVAudioSessionRouteChangeNotification", ("AVAudioSessionRouteChangeReasonKey", 2));
            await Until(test, () => Audio.SessionState == AudioSessionState.ResumeRequired);
            Post("AVAudioSessionRouteChangeNotification", ("AVAudioSessionRouteChangeReasonKey", 1));
            await Frozen(test, capture);
            Expect.Equal(AudioSessionState.ResumeRequired, Audio.SessionState);
            await Resume(test, capture, false);
            await VerifyRecovery(phase, 1);

            phase = "media_reset";
            Post("AVAudioSessionMediaServicesWereLostNotification");
            await Until(test, () => Audio.SessionState == AudioSessionState.Unavailable);
            RejectResume();
            await Frozen(test, capture);
            Post("AVAudioSessionMediaServicesWereResetNotification");
            await Until(test, () => Audio.SessionState == AudioSessionState.ResumeRequired);
            await Frozen(test, capture);
            await Resume(test, capture, false);
            await VerifyRecovery(phase, 2);
            Expect.IsTrue(voice.Read().PlayedSeconds >= started);
            Expect.Equal(AudioRenderState.Playing, voice.Read().State);
            capture.Observe(test, "after_session_recovery");
            test.Observe("session_recovery", new Dictionary<string, object?> {
                ["source"] = "in-process AVAudioSession notification injection",
                ["interruption_cycles"] = 2, ["route_loss_cycles"] = 1, ["media_reset_cycles"] = 1,
                ["transitions"] = transitions, ["clock_pause_verified"] = true,
                ["capture_suspension_verified"] = true, ["voice_preserved"] = true,
                ["physical_phone_call"] = "not exercised",
            });
        }
        finally {
            Post("AVAudioSessionInterruptionNotification",
                ("AVAudioSessionInterruptionTypeKey", 0), ("AVAudioSessionInterruptionOptionKey", 1));
            if (Audio.SessionState == AudioSessionState.Unavailable)
                Post("AVAudioSessionMediaServicesWereResetNotification");
            if (Audio.SessionState == AudioSessionState.ResumeRequired) Audio.ResumeSession();
            Audio.Paused = false;
        }

        async Task VerifyRecovery(string expectedPhase, int count)
        {
            await Until(test, () => losses.Count >= count && replacements.Count >= count);
            Expect.Equal(count, losses.Count);
            Expect.Equal(count, replacements.Count);
            Expect.Equal(expectedPhase, replacements[count - 1]);
            var loss = losses[count - 1];
            Expect.Equal(expectedPhase, loss.Phase);
            Expect.Equal("audio output stopped; attempting device recovery", loss.Error);
            Expect.Equal(AudioSessionState.Active, loss.State);
            Expect.IsTrue(Audio.OutputError is null && Audio.SessionError is null);
            Expect.Equal(AudioBackend.Phase, Audio.OutputFormat!.Value.Backend);
            test.Observe("output_recovery", new Dictionary<string, object?> {
                ["phase"] = expectedPhase, ["loss_notices"] = 1, ["replacement_observed"] = true,
                ["loss_error"] = loss.Error, ["output_error_cleared"] = true,
                ["capture_active"] = capture.Session.IsCapturing && !capture.Session.IsSuspended,
            });
        }
    }

    private static void RejectResume()
    {
        bool rejected = false;
        try { Audio.ResumeSession(); }
        catch (InvalidOperationException) { rejected = true; }
        Expect.IsTrue(rejected, "An active OS interruption must reject application resume");
    }

    private static async Task Frozen(TestContext test, AppleCapture capture)
    {
        await Until(test, () => capture.Session.IsSuspended);
        Thread.Sleep(50);
        capture.Drain();
        double clock = Audio.DspTime;
        AudioInputPosition position = capture.Session.Position;
        Thread.Sleep(100);
        await test.Wait.Frames(2);
        Expect.Equal(clock, Audio.DspTime);
        Expect.Equal(position, capture.Session.Position);
    }

    private static async Task Resume(TestContext test, AppleCapture capture, bool paused)
    {
        ulong after = capture.Session.Position.Captured;
        double clock = Audio.DspTime;
        Audio.ResumeSession();
        await Until(test, () => Audio.SessionState == AudioSessionState.Active);
        Expect.Equal(paused, Audio.Paused);
        if (paused) Expect.Equal(clock, Audio.DspTime);
        Audio.Paused = false;
        await Until(test, () => {
            capture.Drain();
            return Audio.OutputFormat is { Backend: AudioBackend.Phase }
                && Audio.OutputError is null && Audio.DspTime > clock + 0.05 && capture.Ready(after);
        });
    }

    private static async Task Until(TestContext test, Func<bool> ready)
    {
        var timer = Stopwatch.StartNew();
        while (!ready()) {
            if (timer.Elapsed > TimeSpan.FromSeconds(8))
                throw new InvalidOperationException($"Session recovery timed out: {Audio.SessionState}, {Audio.SessionError}, {Audio.OutputError}");
            Thread.Sleep(5);
            await test.Wait.Frames(1);
        }
    }

    // Use the platform's exported notification/key objects, so the test goes
    // through the same observer path as AVAudioSession. This does not simulate
    // an actual phone call or remove a physical route.
    private static void Post(string notification, params (string Key, nuint Value)[] fields)
    {
        nint pool = Send(Class("NSAutoreleasePool"), Selector("new"));
        nint keys = Marshal.AllocHGlobal(fields.Length * IntPtr.Size);
        nint values = Marshal.AllocHGlobal(fields.Length * IntPtr.Size);
        try {
            nint foundation = NativeLibrary.Load("/System/Library/Frameworks/AVFAudio.framework/AVFAudio");
            try {
                for (int index = 0; index < fields.Length; index++) {
                    Marshal.WriteIntPtr(keys, index * IntPtr.Size,
                        Marshal.ReadIntPtr(NativeLibrary.GetExport(foundation, fields[index].Key)));
                    Marshal.WriteIntPtr(values, index * IntPtr.Size,
                        Number(Class("NSNumber"), Selector("numberWithUnsignedInteger:"), fields[index].Value));
                }
                nint dictionary = Dictionary(Class("NSDictionary"), Selector("dictionaryWithObjects:forKeys:count:"),
                    values, keys, (nuint)fields.Length);
                nint name = Marshal.ReadIntPtr(NativeLibrary.GetExport(foundation, notification));
                nint session = Send(Class("AVAudioSession"), Selector("sharedInstance"));
                Notify(Send(Class("NSNotificationCenter"), Selector("defaultCenter")),
                    Selector("postNotificationName:object:userInfo:"), name, session, dictionary);
            }
            finally { NativeLibrary.Free(foundation); }
        }
        finally {
            Marshal.FreeHGlobal(values);
            Marshal.FreeHGlobal(keys);
            SendVoid(pool, Selector("drain"));
        }
    }

    private static nint Class(string name) => Utf8(name, GetClass);
    private static nint Selector(string name) => Utf8(name, RegisterSelector);
    private static nint Utf8(string text, Func<nint, nint> read)
    {
        nint value = Marshal.StringToCoTaskMemUTF8(text);
        try { return read(value); }
        finally { Marshal.FreeCoTaskMem(value); }
    }

    private const string ObjC = "/usr/lib/libobjc.A.dylib";
    [DllImport(ObjC, EntryPoint = "objc_getClass")]
    private static extern nint GetClass(nint name);
    [DllImport(ObjC, EntryPoint = "sel_registerName")]
    private static extern nint RegisterSelector(nint name);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")]
    private static extern nint Send(nint receiver, nint selector);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")]
    private static extern void SendVoid(nint receiver, nint selector);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")]
    private static extern nint Number(nint receiver, nint selector, nuint value);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")]
    private static extern nint Dictionary(nint receiver, nint selector, nint values, nint keys, nuint count);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")]
    private static extern void Notify(nint receiver, nint selector, nint name, nint source, nint info);
}
