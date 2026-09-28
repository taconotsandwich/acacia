import CoreAudio
import Foundation
import Darwin

func check(_ status: OSStatus, _ operation: String) {
    if status != noErr {
        fputs("\(operation): OSStatus \(status)\n", stderr)
        exit(1)
    }
}

let name = ProcessInfo.processInfo.environment["ACACIA_DEVICE_NOTIFICATION_TEST_NAME"]!
var address = AudioObjectPropertyAddress(
    mSelector: kAudioHardwarePropertyDefaultOutputDevice,
    mScope: kAudioObjectPropertyScopeGlobal,
    mElement: kAudioObjectPropertyElementMain)
var physical = AudioDeviceID(0)
var size = UInt32(MemoryLayout<AudioDeviceID>.size)
check(AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &physical), "read default output")
address.mSelector = kAudioDevicePropertyDeviceUID
let uidStorage = UnsafeMutablePointer<CFString?>.allocate(capacity: 1)
uidStorage.initialize(to: nil)
defer {
    uidStorage.deinitialize(count: 1)
    uidStorage.deallocate()
}
size = UInt32(MemoryLayout<CFString?>.size)
check(AudioObjectGetPropertyData(physical, &address, 0, nil, &size, uidStorage), "read output UID")
guard let uid = uidStorage.pointee else {
    fputs("default output has no UID\n", stderr)
    exit(1)
}

let description: [String: Any] = [
    kAudioAggregateDeviceNameKey: name,
    kAudioAggregateDeviceUIDKey: name,
    kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: uid as String]],
    kAudioAggregateDeviceIsPrivateKey: false,
]
var aggregate = AudioDeviceID(0)
check(AudioHardwareCreateAggregateDevice(description as CFDictionary, &aggregate), "create test aggregate")
defer {
    check(AudioHardwareDestroyAggregateDevice(aggregate), "destroy test aggregate")
}
print("ready")
fflush(stdout)
_ = readLine()
