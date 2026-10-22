use super::*;
use acacia_gpu::{TextureFormat, TextureHandle};
use acacia_render::debug::compiled_pass_names;

#[test]
fn bins_split_sixteen_stops_either_side_of_one_evenly() {
    for nothing in [0.0, -1.0, f32::NAN, (-17.0f32).exp2()] {
        assert_eq!(luminance_bin(nothing), 0, "{nothing}");
    }
    assert_eq!(luminance_bin((-16.0f32).exp2()), 1);
    assert_eq!(luminance_bin(1.0), 128);
    assert_eq!(luminance_bin((16.0f32).exp2()), 255);
    assert_eq!(luminance_bin(f32::INFINITY), 255);
    let histogram = LuminanceHistogram {
        bins: [0; LUMINANCE_HISTOGRAM_BINS],
        pre_exposure: 1.0,
    };
    for luminance in [0.25f32, 1.0, 4.0, 1000.0] {
        let middle = histogram
            .bin_log2_luminance(luminance_bin(luminance))
            .unwrap();
        assert!(
            (middle - luminance.log2()).abs() <= BIN_STOPS / 2.0,
            "{luminance}"
        );
    }
    assert_eq!(histogram.bin_log2_luminance(0), None);
    assert_eq!(histogram.bin_log2_luminance(LUMINANCE_HISTOGRAM_BINS), None);
}

#[test]
fn a_bins_luminance_takes_the_pre_exposure_back_out() {
    let histogram = LuminanceHistogram {
        bins: [0; LUMINANCE_HISTOGRAM_BINS],
        pre_exposure: 0.25,
    };
    let bin = luminance_bin(1.0);
    let scene = histogram.bin_log2_luminance(bin).unwrap();
    assert!((scene - 2.0).abs() <= BIN_STOPS / 2.0, "{scene}");
}

#[test]
fn the_grid_keeps_the_views_proportions_within_its_most_points() {
    assert_eq!(luminance_grid(1920, 1080), (256, 144));
    assert_eq!(luminance_grid(3840, 2160), (256, 144));
    assert_eq!(luminance_grid(64, 32), (64, 32));
    assert_eq!(luminance_grid(1080, 1920), (81, 144));
    assert_eq!(luminance_grid(10_000, 10), (256, 1));
    assert_eq!(luminance_grid(0, 0), (1, 1));
}

#[test]
fn a_histogram_reads_its_bins_little_endian() {
    let bytes: Vec<u8> = (0..LUMINANCE_HISTOGRAM_BINS as u32)
        .flat_map(|bin| bin.to_le_bytes())
        .collect();
    let histogram = LuminanceHistogram::from_bytes(&bytes, 0.5).unwrap();
    assert_eq!(histogram.bins[0], 0);
    assert_eq!(histogram.bins[255], 255);
    assert_eq!(histogram.count(), (0..256u64).sum());
    assert_eq!(histogram.pre_exposure, 0.5);
    assert_eq!(LuminanceHistogram::from_bytes(&bytes[4..], 1.0), None);
    assert_eq!(LuminanceHistogram::from_bytes(&bytes[..1023], 1.0), None);
}

#[test]
fn the_meter_measures_nothing_without_its_pipeline() {
    let mut graph = RenderGraph::new(64, 64);
    graph.add_pass("scene", |builder| {
        builder.write_color("hdr", TextureFormat::Rgba16Float);
    });
    ExposureMeterFeature.build(&mut graph, &World::new());
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("present", |builder| {
        builder.read("hdr");
        builder.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().unwrap();
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec!["scene", "present"]
    );
}
