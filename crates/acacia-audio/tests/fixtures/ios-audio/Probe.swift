import UIKit
import AVFAudio

struct CheckFailure: Error { let message: String }

func require(_ condition: Bool, _ message: String) throws {
    if !condition { throw CheckFailure(message: message) }
}

func waitFor(_ message: String, _ condition: () -> Bool) throws {
    let deadline = Date().addingTimeInterval(5)
    while !condition() {
        try require(Date() < deadline, message)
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
        object: AVAudioSession.sharedInstance(), userInfo: [AVAudioSessionRouteChangeReasonKey: reason.rawValue])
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
    try waitFor("route-loss activation failed") { audio_probe_state(probe) == 0 }
    try require(audio_probe_paused(probe, -1) == 1, "route-loss recovery cleared manual pause")
    _ = audio_probe_paused(probe, 0)
    try waitFor("route-loss output did not recover") {
        _ = audio_probe_alive(probe)
        return audio_probe_samples(probe) > frozen + 1024
    }
    try waitFor("route-loss capture did not recover") { audio_probe_read(probe) > 0 }
    try require(audio_probe_alive(probe) == 1, "route-loss recovery lost looping voice")
}

func checks() throws {
    let session = AVAudioSession.sharedInstance()
    try session.setCategory(.playAndRecord, options: [.defaultToSpeaker, .allowBluetoothHFP])
    try session.setActive(true)
    guard let probe = audio_probe_create() else { throw CheckFailure(message: "native initialization failed") }
    defer { audio_probe_destroy(probe) }
    try waitFor("output never started") { audio_probe_samples(probe) > 2048 }
    try waitFor("capture never started") {
        let read = audio_probe_read(probe)
        return read >= 0 && read & 0xffffff > 0
    }
    for cycle in 0..<6 {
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
        interrupt(false, resume: cycle % 3 != 0)
        if cycle % 3 == 0 {
            try require(audio_probe_state(probe) == 2, "missing resume-required state")
            Thread.sleep(forTimeInterval: 0.05)
            try require(audio_probe_samples(probe) == frozen, "resumed without consent")
            try require(audio_probe_resume(probe) == 0, "explicit resume rejected")
        }
        try waitFor("session failed to activate") { audio_probe_state(probe) == 0 }
        try require(audio_probe_paused(probe, -1) == (paused ? 1 : 0), "resume overwrote manual pause")
        if paused {
            Thread.sleep(forTimeInterval: 0.05)
            try require(audio_probe_samples(probe) == frozen, "manually paused output advanced")
        }
        _ = audio_probe_paused(probe, 0)
        try waitFor("output did not restart") { audio_probe_samples(probe) > frozen + 1024 }
        var first = Int32(0)
        try waitFor("capture did not restart") {
            first = audio_probe_read(probe)
            return first != 0
        }
        try require(first >= 0 && first & (1 << 24) != 0, "resumed capture lacks discontinuity")
        try require(audio_probe_alive(probe) == 1, "interruption lost looping voice")
    }
    for _ in 0..<3 {
        let before = audio_probe_samples(probe)
        route(.override)
        Thread.sleep(forTimeInterval: 0.15)
        var read = Int32(0)
        try waitFor("invalidated input did not recover") {
            read = audio_probe_read(probe)
            return read < 0 || read & (1 << 24) != 0
        }
        try require(read > 0, "input recovery closed the session")
        try waitFor("invalidated output did not recover") {
            _ = audio_probe_alive(probe)
            return audio_probe_samples(probe) > before + 1024
        }
        try require(audio_probe_alive(probe) == 1, "route recovery lost looping voice")
        Thread.sleep(forTimeInterval: 0.4)
    }
    try checkRouteLoss(probe, interrupted: false)
    try checkRouteLoss(probe, interrupted: true)
    if #available(iOS 18.2, *) {
        let initial = audio_probe_processing(probe, -1)
        try require(initial & 256 != 0, "hardware AEC control unavailable on supported iOS")
        try require(initial & 255 == (session.isEchoCancelledInputEnabled ? 2 : 1), "AEC status differs from AVAudioSession")
        let preference = session.prefersEchoCancelledInput
        let preferred = audio_probe_processing(probe, 1)
        try require(preferred == 1 || preferred == 2, "preferred AEC prevented capture")
        try require(session.prefersEchoCancelledInput == preference, "temporary preference leaked into existing capture")
        if !session.isEchoCancelledInputAvailable {
            try require(audio_probe_processing(probe, 2) == -1, "required AEC succeeded without hardware confirmation")
            try require(session.prefersEchoCancelledInput == preference, "failed required request changed preference")
        }
        try require(audio_probe_processing(probe, 3) == 1, "required-disabled AEC did not confirm disabled state")
        try waitFor("processing change lost original capture") { audio_probe_read(probe) > 0 }
        try waitFor("processing change lost voice") { audio_probe_alive(probe) == 1 }
    }
}

@main final class ProbeApp: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        window = UIWindow(frame: UIScreen.main.bounds)
        let controller = UIViewController()
        controller.view.backgroundColor = .white
        window?.rootViewController = controller
        window?.makeKeyAndVisible()
        DispatchQueue.global().async {
            let code: Int32
            do { try checks(); print("PASS iOS lifecycle, route recovery, and hardware AEC capability/requirements"); code = 0 }
            catch { print("FAIL \(error)"); code = 1 }
            fflush(stdout)
            DispatchQueue.main.async { exit(code) }
        }
        return true
    }
}
