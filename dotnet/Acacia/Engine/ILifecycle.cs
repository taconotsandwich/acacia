namespace Acacia.Engine;

/// <summary>Called once when the behaviour is first created, before any Start or Update calls.</summary>
public interface IAwake { void Awake(); }

/// <summary>Called each time the behaviour becomes enabled.</summary>
public interface IOnEnable { void OnEnable(); }

/// <summary>Called each time the behaviour becomes disabled.</summary>
public interface IOnDisable { void OnDisable(); }

/// <summary>Called once before the first Update, after Awake and OnEnable have completed.</summary>
public interface IStart { void Start(); }

/// <summary>Called every frame while the behaviour is enabled.</summary>
public interface IUpdate { void Update(); }

/// <summary>Called at a fixed timestep, independent of frame rate. Used for physics updates.</summary>
public interface IFixedUpdate { void FixedUpdate(); }

/// <summary>Called every frame after all Update callbacks have finished.</summary>
public interface ILateUpdate { void LateUpdate(); }

/// <summary>Called when the behaviour or its Node is destroyed.</summary>
public interface IOnDestroy { void OnDestroy(); }

/// <summary>Called once, on every live behaviour, after the application has been asked to exit and before anything is torn down.</summary>
public interface IOnApplicationQuit { void OnApplicationQuit(); }

/// <summary>Called when the application gains input focus: it held no focused window and now holds at least one. Moving focus between two windows of the same application is not a gain.</summary>
public interface IOnApplicationFocusGained { void OnApplicationFocusGained(); }

/// <summary>Called when the application loses input focus: its last focused window stopped being focused.</summary>
public interface IOnApplicationFocusLost { void OnApplicationFocusLost(); }
