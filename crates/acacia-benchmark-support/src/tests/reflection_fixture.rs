use super::*;

#[test]
fn first_order_images_mirror_the_source_across_each_wall() {
    let center = Vec3::new(1.0, 2.0, 3.0);
    let half_extents = Vec3::new(2.0, 4.0, 8.0);
    let source = Vec3::new(1.5, 2.5, 3.5);
    let images = mirrored(center, half_extents, Quat::IDENTITY, source, 1);
    assert_eq!(
        images,
        [
            (Vec3::new(4.5, 2.5, 3.5), 1),
            (Vec3::new(-3.5, 2.5, 3.5), 1),
            (Vec3::new(1.5, 9.5, 3.5), 1),
            (Vec3::new(1.5, -6.5, 3.5), 1),
            (Vec3::new(1.5, 2.5, 18.5), 1),
            (Vec3::new(1.5, 2.5, -13.5), 1),
        ]
    );
}

#[test]
fn each_image_keeps_the_fewest_bounces_that_reach_it() {
    let source = Vec3::new(0.25, 0.5, 0.0);
    let images = mirrored(Vec3::ZERO, Vec3::ONE, Quat::IDENTITY, source, 2);
    let orders = [1, 2].map(|order| images.iter().filter(|(_, bounces)| *bounces == order).count());
    assert_eq!(orders, [6, 18], "six walls, then six double bounces and twelve corners");
    assert!(images.iter().all(|(image, _)| *image != source));
    assert!(
        images.contains(&(Vec3::new(4.25, 0.5, 0.0), 2)),
        "two box widths along +X"
    );
    assert!(images.contains(&(Vec3::new(1.75, 1.5, 0.0), 2)), "the +X +Y corner");
}
