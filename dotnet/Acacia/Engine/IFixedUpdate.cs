namespace Acacia.Engine;

/// <summary>Called at a fixed timestep, independent of frame rate. Used for physics updates.</summary>
public interface IFixedUpdate
{
    void FixedUpdate();
}
