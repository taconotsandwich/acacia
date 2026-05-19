namespace Acacia.Engine;

/// <summary>Implemented by scripts that receive typed engine events.</summary>
public interface IHandle<in TEvent> where TEvent : struct
{
    void Handle(TEvent e);
}
