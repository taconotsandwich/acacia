namespace Acacia.Engine;

/// <summary>Runs one handler with one event's arguments. A struct, so a dispatch allocates nothing.</summary>
internal interface IInputHandlerInvoker
{
    void Invoke(InputHandler handler);
}
