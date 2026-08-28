use ash::vk;

use crate::session::backing_image_extent;

#[test]
fn odd_av1_extents_use_even_420_backing_images_without_changing_the_coded_extent() {
    let coded = vk::Extent2D {
        width: 63,
        height: 65,
    };

    let backing = backing_image_extent(coded).expect("an odd coded extent can be padded");

    assert_eq!(backing.width, 64);
    assert_eq!(backing.height, 66);
    assert_eq!(coded.width, 63);
    assert_eq!(coded.height, 65);
}

#[test]
fn even_av1_extents_do_not_add_backing_image_padding() {
    let coded = vk::Extent2D {
        width: 64,
        height: 66,
    };

    assert_eq!(
        backing_image_extent(coded).expect("an even coded extent is directly usable"),
        coded
    );
}
