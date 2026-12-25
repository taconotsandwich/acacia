pub fn register() {
    struct Package;
    acacia_scripting_core::requested_assets::register::<Package>(&[
        <acacia_animation_core::BoneMask as acacia_core::Asset>::TYPE_NAME,
        <acacia_animation_core::ParameterLayout as acacia_core::Asset>::TYPE_NAME,
    ]);
    acacia_scripting_ffi::package_hooks::register_schedule_hooks::<Package>(
        acacia_scripting_ffi::package_hooks::ScheduleHooks {
            before_dispatch: Some(crate::checkpoints::install),
            ..Default::default()
        },
    );
    crate::retain_domain_ffi_exports();
}
