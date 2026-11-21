import UIKit
import AVFAudio
import AudioToolbox

struct CheckFailure: Error { let message: String }

func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw CheckFailure(message: message) }
}

func waitFor(_ message: String, probe: UnsafeMutableRawPointer? = nil, _ condition: () -> Bool) throws {
    let deadline = Date().addingTimeInterval(5)
    while true {
        if let probe { audio_probe_update(probe) }
        if condition() { return }
        if Date() >= deadline {
            if let probe {
                print("Timeout: state=\(audio_probe_state(probe)), samples=\(audio_probe_samples(probe)), paused=\(audio_probe_paused(probe, -1)), alive=\(audio_probe_alive(probe))")
            }
            throw CheckFailure(message: message)
        }
        Thread.sleep(forTimeInterval: 0.01)
    }
}

func interrupt(_ began: Bool, resume: Bool = false) {
    NotificationCenter.default.post(name: AVAudioSession.interruptionNotification,
        object: AVAudioSession.sharedInstance(), userInfo: [
            AVAudioSessionInterruptionTypeKey: began ? AVAudioSession.InterruptionType.began.rawValue : AVAudioSession.InterruptionType.ended.rawValue,
            AVAudioSessionInterruptionOptionKey: resume ? AVAudioSession.InterruptionOptions.shouldResume.rawValue : 0,
        ])
}

func route(_ reason: AVAudioSession.RouteChangeReason) {
    NotificationCenter.default.post(name: AVAudioSession.routeChangeNotification,
        object: AVAudioSession.sharedInstance(), userInfo: [
            AVAudioSessionRouteChangeReasonKey: reason.rawValue,
            "AcaciaProbeInjected": true,
        ])
}

func checkRouteLoss(_ probe: UnsafeMutableRawPointer, interrupted: Bool) throws {
    _ = audio_probe_paused(probe, 1)
    if interrupted { interrupt(true) }
    route(.oldDeviceUnavailable)
    try require(audio_probe_state(probe) == (interrupted ? 1 : 2), "route loss did not suspend session")
    route(.newDeviceAvailable)
    if interrupted { interrupt(false, resume: true) }
    try require(audio_probe_state(probe) == 2, "reconnection bypassed route-loss consent")
    let frozen = audio_probe_samples(probe)
    Thread.sleep(forTimeInterval: 0.1)
    try require(audio_probe_samples(probe) == frozen, "route loss advanced the DSP clock")
    try require(audio_probe_resume(probe) == 0, "route-loss resume rejected")
    try waitFor("route-loss activation failed", probe: probe) { audio_probe_state(probe) == 0 }
    try require(audio_probe_paused(probe, -1) == 1, "route-loss recovery cleared manual pause")
    _ = audio_probe_paused(probe, 0)
    try waitFor("route-loss output did not recover", probe: probe) {
        _ = audio_probe_alive(probe)
        return audio_probe_samples(probe) > frozen + 1024
    }
    try waitFor("route-loss capture did not recover", probe: probe) { audio_probe_read(probe) > 0 }
    try require(audio_probe_alive(probe) == 1, "route-loss recovery lost looping voice")
}

func checkMediaReset(_ probe: UnsafeMutableRawPointer) throws {
    let session = AVAudioSession.sharedInstance()
    NotificationCenter.default.post(name: AVAudioSession.mediaServicesWereLostNotification, object: session)
    try require(audio_probe_state(probe) == 4, "media loss did not suspend shared I/O")
    try require(audio_probe_resume(probe) < 0, "media loss accepted premature resume")
    Thread.sleep(forTimeInterval: 0.1)
    let beforeReset = audio_probe_samples(probe)
    NotificationCenter.default.post(name: AVAudioSession.mediaServicesWereResetNotification, object: session)
    try require(audio_probe_state(probe) == 2, "media reset did not request consent")
    Thread.sleep(forTimeInterval: 0.1)
    try require(audio_probe_samples(probe) == beforeReset, "media reset resumed without consent")
    try require(audio_probe_resume(probe) == 0, "media reset activation rejected")
    try waitFor("media reset did not recover shared output", probe: probe) {
        _ = audio_probe_alive(probe)
        return audio_probe_state(probe) == 0 && audio_probe_samples(probe) > beforeReset + 1024
    }
    try waitFor("media reset lost original capture", probe: probe) { audio_probe_read(probe) > 0 }
    try require(audio_probe_alive(probe) == 1, "media reset lost the voice")
}

func checkEchoProcessing(_ probe: UnsafeMutableRawPointer, mode: Int32) throws -> Int32 {
    let opened = audio_probe_processing(probe, mode)
    if opened < 0 { return opened }
    defer { _ = audio_probe_secondary(probe, 0) }
    var actual = Int32(0)
    try waitFor("AEC input never captured with confirmed processing", probe: probe) {
        let captured = audio_probe_secondary(probe, -1)
        actual = audio_probe_processing_status(probe, 1) & 255
        let confirmed = mode == 2 ? actual == 2 : (mode == 3 ? actual == 1 : actual == 1 || actual == 2)
        return captured > 0 && confirmed
    }
    print("AEC mode \(mode) captured with state \(actual)")
    return actual
}

func checkVoiceProcessing(_ probe: UnsafeMutableRawPointer, gainAvailable: Bool) throws {
    for gain in (gainAvailable ? [Int32(3), 2] : [Int32(0)]) {
        print("Voice processing with AGC mode \(gain)")
        let expected = Int32(2 | (2 << 8) | ((gain == 2 ? 2 : (gain == 3 ? 1 : 0)) << 16))
        try require(audio_probe_voice_processing(probe, 2, 2, gain, 1) >= 0, "required voice processing/AGC input failed to open")
        try waitFor("processed input never captured with the required state", probe: probe) {
            audio_probe_secondary(probe, -1) > 0 && audio_probe_processing_status(probe, 1) == expected
        }
        try require(audio_probe_processing_status(probe, 0) == expected, "original input did not report shared processing")
        for _ in 0..<3 {
            route(.routeConfigurationChange)
            try waitFor("configuration change lost processed capture", probe: probe) {
                audio_probe_secondary(probe, -1) > 0 && audio_probe_processing_status(probe, 1) == expected
            }
        }
        try require(audio_probe_voice_processing(probe, 3, 0, 0, 0) == -1, "conflicting required-disabled AEC succeeded")
        try require(audio_probe_voice_processing(probe, 0, 3, 0, 0) == -1, "conflicting required-disabled NS succeeded")
        try require(audio_probe_voice_processing(probe, 0, 0, gain == 2 ? 3 : 2, 0) == -1, "conflicting AGC requirement succeeded")
        if !gainAvailable {
            try require(audio_probe_voice_processing(probe, 0, 0, 3, 0) == -1, "unconfirmed disabled AGC satisfied a hard requirement")
        }
        try require(audio_probe_processing_status(probe, 1) == expected, "rejected request changed processing state")
        try require(audio_probe_switch(probe) == 0, "processed output replacement failed")
        try waitFor("output replacement lost voice processing", probe: probe) { audio_probe_secondary(probe, -1) > 0 }
        try checkRouteLoss(probe, interrupted: true)
        try checkMediaReset(probe)
        try waitFor("processed input did not recover", probe: probe) { audio_probe_secondary(probe, -1) > 0 }
        try require(audio_probe_processing_status(probe, 1) == expected, "route recovery changed processing requirements")
        _ = audio_probe_secondary(probe, 0)
        try waitFor("closing processed capture did not restore raw processing", probe: probe) {
            audio_probe_processing_status(probe, 0) == 0x010101
        }
        try waitFor("closing processed capture stopped original input", probe: probe) { audio_probe_read(probe) > 0 }
        try require(audio_probe_alive(probe) == 1, "processing switch lost the looping voice")
    }
    try require(audio_probe_voice_processing(probe, 3, 3, 3, 1) >= 0, "required raw capture failed")
    try waitFor("required raw capture never confirmed disabled processing", probe: probe) {
        audio_probe_secondary(probe, -1) > 0 && audio_probe_processing_status(probe, 1) == 0x010101
    }
    try require(audio_probe_voice_processing(probe, 1, 1, 1, 0) == 0x010101, "preferred processing overrode required raw capture")
    try require(audio_probe_voice_processing(probe, 0, 2, 0, 0) == -1, "required NS overrode required raw capture")
    _ = audio_probe_secondary(probe, 0)
}

func activeSession() throws -> AVAudioSession {
    let session = AVAudioSession.sharedInstance()
    try session.setCategory(.playAndRecord, options: [.defaultToSpeaker, .allowBluetoothHFP])
    try session.setActive(true)
    return session
}

func checks() throws {
    let session = try activeSession()
    let reference = checkReferenceVoiceProcessing()
    let voiceAvailable = reference.voice
    try require(audio_probe_device_notifications() == 0, "device notification ownership failed")
    let routeObserver = NotificationCenter.default.addObserver(forName: AVAudioSession.routeChangeNotification, object: session, queue: nil) { notification in
        let reason = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] ?? "missing"
        let injected = notification.userInfo?["AcaciaProbeInjected"] as? Bool ?? false
        let ports = session.currentRoute.outputs.map { "\($0.portType.rawValue):\($0.portName)" }
        print("Route notification: reason=\(reason), injected=\(injected), rate=\(session.sampleRate), inputs=\(session.inputNumberOfChannels), category=\(session.category.rawValue), outputs=\(ports)")
    }
    defer { NotificationCenter.default.removeObserver(routeObserver) }
    var candidate: UnsafeMutableRawPointer?
    try waitFor("native initialization failed") {
        candidate = audio_probe_create()
        return candidate != nil
    }
    guard let probe = candidate else { throw CheckFailure(message: "native initialization failed") }
    defer { audio_probe_destroy(probe) }
    try waitFor("output never started", probe: probe) { audio_probe_samples(probe) > 2048 }
    try waitFor("capture never started", probe: probe) {
        let read = audio_probe_read(probe)
        return read >= 0 && read & 0xffffff > 0
    }
    for cycle in 0..<6 {
        print("Interruption cycle \(cycle)")
        let paused = cycle % 2 == 1
        _ = audio_probe_paused(probe, paused ? 1 : 0)
        interrupt(true)
        try require(audio_probe_state(probe) == 1, "missing interruption state")
        try require(audio_probe_resume(probe) < 0, "resumed while interrupted")
        Thread.sleep(forTimeInterval: 0.1)
        let frozen = audio_probe_samples(probe)
        Thread.sleep(forTimeInterval: 0.05)
        try require(audio_probe_samples(probe) == frozen, "interruption advanced DSP clock")
        while true {
            let read = audio_probe_read(probe)
            try require(read >= 0, "interruption lost capture session")
            if read & 0xffffff == 0 { break }
        }
        let resumedSourceFrame = audio_probe_captured(probe)
        interrupt(false, resume: cycle % 3 != 0)
        if cycle % 3 == 0 {
            try require(audio_probe_state(probe) == 2, "missing resume-required state")
            Thread.sleep(forTimeInterval: 0.05)
            try require(audio_probe_samples(probe) == frozen, "resumed without consent")
            try require(audio_probe_resume(probe) == 0, "explicit resume rejected")
        }
        try waitFor("session failed to activate", probe: probe) { audio_probe_state(probe) == 0 }
        try require(audio_probe_paused(probe, -1) == (paused ? 1 : 0), "resume overwrote manual pause")
        if paused {
            Thread.sleep(forTimeInterval: 0.05)
            try require(audio_probe_samples(probe) == frozen, "manually paused output advanced")
        }
        _ = audio_probe_paused(probe, 0)
        try waitFor("output did not restart", probe: probe) { audio_probe_samples(probe) > frozen + 1024 }
        var first = Int32(0)
        try waitFor("capture did not restart", probe: probe) {
            first = audio_probe_read(probe)
            // Conversion can retain old PCM until the new span supplies its
            // boundary. Only the first resumed source frame carries the gap.
            return first < 0 || (first & 0xffffff > 0 && audio_probe_read_source_frame(probe) >= resumedSourceFrame)
        }
        try require(audio_probe_read_source_frame(probe) == resumedSourceFrame, "capture skipped the resumed source boundary")
        try require(first >= 0 && first & (1 << 24) != 0, "resumed capture lacks discontinuity")
        try require(audio_probe_alive(probe) == 1, "interruption lost looping voice")
    }
    for _ in 0..<3 {
        let before = audio_probe_samples(probe)
        route(.override)
        Thread.sleep(forTimeInterval: 0.15)
        var read = Int32(0)
        try waitFor("invalidated input did not recover", probe: probe) {
            read = audio_probe_read(probe)
            return read < 0 || read & (1 << 24) != 0
        }
        try require(read > 0, "input recovery closed the session")
        try waitFor("invalidated output did not recover", probe: probe) {
            _ = audio_probe_alive(probe)
            return audio_probe_samples(probe) > before + 1024
        }
        try require(audio_probe_alive(probe) == 1, "route recovery lost looping voice")
        Thread.sleep(forTimeInterval: 0.4)
    }
    try checkRouteLoss(probe, interrupted: false)
    try checkRouteLoss(probe, interrupted: true)
    for rate in [Int32(44_100), 24_000, 96_000] {
        print("Opening second input at \(rate) Hz")
        try require(audio_probe_secondary(probe, rate) == 0, "second input could not open")
        try waitFor("second input did not capture", probe: probe) { audio_probe_secondary(probe, -1) > 0 }
        try waitFor("second input stopped original capture", probe: probe) { audio_probe_read(probe) > 0 }
        let before = audio_probe_samples(probe)
        try require(audio_probe_switch(probe) == 0, "output handoff with two captures failed")
        try waitFor("output handoff stopped playback", probe: probe) {
            _ = audio_probe_alive(probe)
            return audio_probe_samples(probe) > before + 1024
        }
        try waitFor("output handoff stopped second input", probe: probe) { audio_probe_secondary(probe, -1) > 0 }
        try require(audio_probe_secondary(probe, 0) == 0, "second input did not close")
        try waitFor("closing second input stopped original capture", probe: probe) { audio_probe_read(probe) > 0 }
        try require(audio_probe_alive(probe) == 1, "duplex reconfiguration lost the voice")
    }
    try checkMediaReset(probe)
    if #available(iOS 18.2, *) {
        let initial = audio_probe_processing(probe, -1)
        try require(initial & 256 != 0, "hardware AEC control unavailable on supported iOS")
        try require(initial & 255 == (session.isEchoCancelledInputEnabled ? 2 : 1), "AEC status differs from AVAudioSession")
        let preference = session.prefersEchoCancelledInput
        let preferred = try checkEchoProcessing(probe, mode: 1)
        try require(preferred == 1 || preferred == 2, "preferred AEC prevented capture")
        try require(session.prefersEchoCancelledInput == preference, "temporary preference leaked into existing capture")
        let required = try checkEchoProcessing(probe, mode: 2)
        try require(required == 2 || (!voiceAvailable && !session.isEchoCancelledInputAvailable && required == -1), "required AEC did not use VoiceProcessingIO fallback")
        try require(session.prefersEchoCancelledInput == preference, "temporary required request changed preference")
        try require(try checkEchoProcessing(probe, mode: 3) == 1, "required-disabled AEC did not confirm disabled state")
        try waitFor("processing change lost original capture", probe: probe) { audio_probe_read(probe) > 0 }
        try waitFor("processing change lost voice", probe: probe) { audio_probe_alive(probe) == 1 }
    }
    if voiceAvailable {
        try checkVoiceProcessing(probe, gainAvailable: reference.gain)
        if !reference.gain { print("SKIP confirmed AGC on/off: native host query unavailable; required-setting rejection verified") }
    } else {
        try require(audio_probe_voice_processing(probe, 0, 2, 0, 0) == -1, "required NS succeeded when platform voice processing is unavailable")
        let optional = audio_probe_voice_processing(probe, 1, 1, 1, 0)
        try require(optional & 0xffff00 == 0x010100, "optional processing did not fall back to RemoteIO")
        try waitFor("failed voice processing lost original capture", probe: probe) { audio_probe_read(probe) > 0 }
        try require(audio_probe_alive(probe) == 1, "failed voice processing lost output")
        print("SKIP active VoiceProcessingIO: native AVAudioEngine also cannot create it on this host")
    }
}

func checkReferenceVoiceProcessing() -> (voice: Bool, gain: Bool) {
    let engine = AVAudioEngine()
    defer { engine.stop() }
    do {
        try engine.inputNode.setVoiceProcessingEnabled(true)
        engine.mainMixerNode.outputVolume = 0
        engine.connect(engine.inputNode, to: engine.mainMixerNode, format: engine.inputNode.outputFormat(forBus: 0))
        try engine.start()
        guard let unit = engine.inputNode.audioUnit else { return (false, false) }
        func read(_ property: AudioUnitPropertyID) -> OSStatus {
            var value = UInt32(99)
            var size = UInt32(MemoryLayout<UInt32>.size)
            return AudioUnitGetProperty(unit, property, kAudioUnitScope_Global, 1, &value, &size)
        }
        let bypass = read(kAUVoiceIOProperty_BypassVoiceProcessing)
        let gain = read(kAUVoiceIOProperty_VoiceProcessingEnableAGC)
        print("Native voice-processing property support: bypass=\(bypass), AGC=\(gain)")
        engine.stop()
        try engine.inputNode.setVoiceProcessingEnabled(false)
        return (bypass == 0, gain == 0)
    } catch {
        print("Native voice processing reference: \(error)")
        return (false, false)
    }
}

@main final class ProbeApp: UIResponder, UIApplicationDelegate {}

@objc(ProbeScene) final class ProbeScene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var started = false

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let windowScene = scene as? UIWindowScene else { return }
        window = UIWindow(windowScene: windowScene)
        let controller = UIViewController()
        controller.view.backgroundColor = .white
        window?.rootViewController = controller
        window?.makeKeyAndVisible()
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        guard !started else { return }
        started = true
        let start: (Bool) -> Void = { granted in
            DispatchQueue.global().async {
                let code: Int32
                do {
                    try require(granted, "microphone permission denied")
                    if CommandLine.arguments.contains("--acacia-bench") {
                        _ = try activeSession()
                        try require(audio_bench_device_notifications() == 0, "notification benchmark failed")
                        print("PASS iOS notification benchmark")
                    } else {
                        try checks()
                        print("PASS iOS lifecycle and processing checks (see any platform skips above)")
                    }
                    code = 0
                }
                catch { print("FAIL \(error)"); code = 1 }
                fflush(stdout)
                DispatchQueue.main.async { exit(code) }
            }
        }
        if #available(iOS 17.0, *) {
            AVAudioApplication.requestRecordPermission(completionHandler: start)
        } else {
            AVAudioSession.sharedInstance().requestRecordPermission(start)
        }
    }
}
