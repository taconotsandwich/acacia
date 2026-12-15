namespace Acacia.Engine;

/// <summary>The input events a handler can subscribe to.</summary>
internal enum InputHandlerEvent : byte
{
    Started,
    Performed,
    Canceled,
    Actuated,
    SchemeChanged,
    DeviceChanged,
    UnpairedDeviceUsed,
    RebindFinished,
}
