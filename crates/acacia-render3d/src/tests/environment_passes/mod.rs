use super::*;

#[test]
fn cloud_quality_reads_each_authored_value_and_refuses_others() {
    assert_eq!(CloudQuality::try_from(0), Ok(CloudQuality::Reference));
    assert_eq!(CloudQuality::try_from(1), Ok(CloudQuality::Low));
    assert_eq!(CloudQuality::try_from(2), Ok(CloudQuality::Medium));
    assert_eq!(CloudQuality::try_from(3), Ok(CloudQuality::High));
    assert_eq!(
        CloudQuality::try_from(4),
        Err("clouds_quality must be Reference, Low, Medium, or High")
    );
}

#[test]
fn cloud_quality_marches_a_fraction_of_the_depth_extent() {
    assert_eq!(CloudQuality::Reference.resolution_scale(), 1.0);
    assert_eq!(CloudQuality::Low.resolution_scale(), 0.25);
    assert_eq!(CloudQuality::Medium.resolution_scale(), 0.5);
    assert_eq!(CloudQuality::High.resolution_scale(), 0.5);
}

#[test]
fn sky_environment_update_reads_each_authored_value_and_refuses_others() {
    assert_eq!(SkyEnvironmentUpdate::try_from(0), Ok(SkyEnvironmentUpdate::OnChange));
    assert_eq!(SkyEnvironmentUpdate::try_from(1), Ok(SkyEnvironmentUpdate::EveryFrame));
    assert_eq!(
        SkyEnvironmentUpdate::try_from(2),
        Err("environment_update must be OnChange or EveryFrame")
    );
}
