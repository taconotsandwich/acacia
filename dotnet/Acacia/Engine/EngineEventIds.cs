using System;

namespace Acacia.Engine;

internal static class EngineEventBlock
{
    internal const ushort Core = 0x0000;
    internal const ushort Input = 0x0100;
    internal const ushort Physics2D = 0x0200;
    internal const ushort Physics3D = 0x0300;
    internal const ushort Tween = 0x0400;
    internal const ushort UI = 0x0500;
    internal const ushort Animation = 0x0600;
    internal const ushort Audio = 0x0700;
    internal const ushort Particles = 0x0800;
    internal const ushort VideoNet = 0x0900;

    internal const uint AllMask = 0xFFFF_FFFFu;
    internal const uint InputMask = 1u << 1;
    internal const uint TweenMask = 1u << 4;
    internal const uint UIMask = 1u << 5;
    internal const uint NetMask = 1u << 9;
}

internal enum EngineEventPhase : byte
{
    Start = 0,
    Update = 1,
    End = 2,
    Cancel = 3,
}

internal static class EngineEventId
{
    // Core (0x0000..=0x00FF)
    internal const ushort AppQuit = 0x0000;
    internal const ushort AppFocusGained = 0x0001;
    internal const ushort AppFocusLost = 0x0002;

    // Input (0x0100..=0x01FF)
    internal const ushort InputAction = 0x0100;
    internal const ushort InputDeviceConnected = 0x0101;
    internal const ushort InputDeviceDisconnected = 0x0102;
    internal const ushort InputUnpairedDeviceUse = 0x0103;
    internal const ushort InputSchemeChanged = 0x0104;
    internal const ushort InputRebind = 0x0105;
    internal const ushort InputActionActuated = 0x0106;

    // Physics 2D (0x0200..=0x02FF)
    internal const ushort Physics2DCollision = 0x0200;
    internal const ushort Physics2DTrigger = 0x0201;
    internal const ushort Physics2DJointBroken = 0x0202;

    // Physics 3D (0x0300..=0x03FF)
    internal const ushort Physics3DCollision = 0x0300;
    internal const ushort Physics3DTrigger = 0x0301;
    internal const ushort Physics3DJointBroken = 0x0302;

    // Tween (0x0400..=0x04FF)
    internal const ushort TweenCompleted = 0x0400;
    internal const ushort TweenTerminated = 0x0401;
    internal const ushort TweenCallback = 0x0402;
    internal const ushort TweenOutput = 0x0403;
    internal const ushort TweenRelease = 0x0404;
    internal const ushort TweenObserver = 0x0405;

    // UI (0x0500..=0x05FF)
    internal const ushort UIMount = 0x0500;
    internal const ushort UIHover = 0x0501;
    internal const ushort UIPress = 0x0502;
    internal const ushort UIClick = 0x0503;
    internal const ushort UIScroll = 0x0504;
    internal const ushort UIPan = 0x0505;
    internal const ushort UIPinch = 0x0506;
    internal const ushort UIFocus = 0x0507;
    internal const ushort UIChange = 0x0508;
    internal const ushort UICommand = 0x0509;
    internal const ushort UISubmit = 0x050A;
    internal const ushort UIDrag = 0x050B;
    internal const ushort UIDragOver = 0x050C;
    internal const ushort UIPopup = 0x050D;
    internal const ushort UIKey = 0x050E;
    internal const ushort UITransition = 0x050F;
    internal const ushort UIAnimation = 0x0510;
    internal const ushort UILayout = 0x0511;
    internal const ushort UILoad = 0x0512;

    // Animation & Timeline (0x0600..=0x06FF)
    internal const ushort AnimationTag = 0x0600;
    internal const ushort Animator2DFinished = 0x0601;
    internal const ushort TimelineMarker = 0x0602;
    internal const ushort TimelineFinished = 0x0603;

    // Audio (0x0700..=0x07FF)
    internal const ushort AudioMarker = 0x0700;
    internal const ushort AudioBeat = 0x0701;
    internal const ushort AudioBar = 0x0702;
    internal const ushort AudioSubdivision = 0x0703;
    internal const ushort AudioProgrammerRequest = 0x0704;
    internal const ushort AudioEventStopped = 0x0705;
    internal const ushort AudioDeviceListChanged = 0x0706;
    internal const ushort AudioInputDeviceLost = 0x0707;
    internal const ushort AudioInputPermission = 0x0708;
    internal const ushort AudioOutputDeviceChanged = 0x0709;
    internal const ushort AudioOutputDeviceFailed = 0x070A;
    internal const ushort AudioSessionStateChanged = 0x070B;
    internal const ushort AudioConcurrencyDecision = 0x070C;

    // Particles (0x0800..=0x08FF)
    internal const ushort ParticleDeath2D = 0x0800;
    internal const ushort ParticleCollision2D = 0x0801;
    internal const ushort ParticleFinished2D = 0x0802;
    internal const ushort ParticleDeath3D = 0x0803;
    internal const ushort ParticleCollision3D = 0x0804;
    internal const ushort ParticleFinished3D = 0x0805;

    // Video & Net (0x0900..=0x09FF)
    internal const ushort VideoSourceLoading = 0x0900;
    internal const ushort VideoSourceReplaced = 0x0901;
    internal const ushort VideoReady = 0x0902;
    internal const ushort VideoStarted = 0x0903;
    internal const ushort VideoPaused = 0x0904;
    internal const ushort VideoStopped = 0x0905;
    internal const ushort VideoSeekCompleted = 0x0906;
    internal const ushort VideoEnded = 0x0907;
    internal const ushort VideoLooped = 0x0908;
    internal const ushort VideoStalled = 0x0909;
    internal const ushort VideoError = 0x090A;
    internal const ushort NetConnected = 0x0910;
    internal const ushort NetDisconnected = 0x0911;
    internal const ushort NetError = 0x0912;
}
