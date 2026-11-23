//! The device, permission and output notices go straight to the ECS event
//! stream from the systems that detect them, so Rust scripts read them
//! through `EventReader<AudioNotice>`. Managed scripts poll `AudioEvents`
//! instead; this system copies those kinds there in the frame Rust readers
//! see them. The event and clock notices reach both through `Notices::push`.

use acacia_ecs::{EventReader, ResMut};

use crate::AudioEvents;
use acacia_audio_device::AudioNotice;

pub(crate) fn audio_notice_forward(
    notices: EventReader<'_, AudioNotice>,
    events: Option<ResMut<'_, AudioEvents>>,
) {
    let Some(mut events) = events else {
        return;
    };
    for notice in notices.read() {
        if matches!(
            notice,
            AudioNotice::DeviceListChanged(_)
                | AudioNotice::InputDeviceLost { .. }
                | AudioNotice::InputPermission(_)
                | AudioNotice::OutputDeviceChanged
                | AudioNotice::OutputDeviceFailed
                | AudioNotice::SessionStateChanged(_)
        ) {
            events.push_managed_notice(notice.clone());
        }
    }
}
