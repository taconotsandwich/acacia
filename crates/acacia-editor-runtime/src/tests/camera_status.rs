use super::*;

fn stub_describe(_world: &World, _width: u32, _height: u32) -> Option<String> {
    None
}

fn stub_count(_world: &World) -> usize {
    0
}

#[test]
fn in_order_sorts_describers_by_order_then_package() {
    let linked = [
        CameraDescriber {
            package: "z-pkg",
            order: 20,
            camera: "CamZ",
            describe: stub_describe,
            count: stub_count,
        },
        CameraDescriber {
            package: "b-pkg",
            order: 10,
            camera: "CamB",
            describe: stub_describe,
            count: stub_count,
        },
        CameraDescriber {
            package: "a-pkg",
            order: 10,
            camera: "CamA",
            describe: stub_describe,
            count: stub_count,
        },
    ];

    let ordered: Vec<&str> = in_order(&linked).into_iter().map(|entry| entry.package).collect();
    assert_eq!(ordered, vec!["a-pkg", "b-pkg", "z-pkg"]);
}
