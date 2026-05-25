namespace Acacia.Engine;

/// <summary>Implemented by scripts that receive typed engine events.</summary>
public interface IHandle<in TEvent>
{
    void Handle(TEvent e);
}
