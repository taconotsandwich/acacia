use super::*;

#[test]
fn images_survive_text_truncation_and_escaped_text_stays_bounded() {
    let image = "a".repeat(128 * 1024);
    let value = bounded(
        json!({"value":{"pngBase64":image,"text":"\u{0}\"\\é".repeat(2000)}}),
        1024,
        &mut |_| None,
    );
    assert_eq!(value["truncated"], true);
    assert_eq!(value["images"][0]["pngBase64"], image);
    let mut text = value;
    text.as_object_mut().unwrap().remove("images");
    assert!(text.to_string().len() <= 1024);
}

#[test]
fn a_job_s_message_is_cut_between_characters() {
    assert_eq!(job_message("Imported 2 assets."), "Imported 2 assets.");
    assert_eq!(job_message(&"éa".repeat(4096)), "éa".repeat(1365));
}

#[test]
fn oversized_images_are_explicitly_omitted() {
    let value = bounded(
        json!({"value":{"pngBase64":"a".repeat(9 * 1024 * 1024)}}),
        1024,
        &mut |_| None,
    );
    assert_eq!(value["value"]["imageTruncated"], true);
    assert!(value.to_string().len() <= 1024);
}

#[test]
fn batches_bound_combined_text_without_losing_retained_images() {
    let step = bounded(
        json!({"value":{"text":"x".repeat(800),"pngBase64":"AAAA"}}),
        1024,
        &mut |_| None,
    );
    let value = batch(json!({"results":vec![step; 8]}), 1024, &mut |_| None);
    assert_eq!(value["truncated"], true);
    assert_eq!(value["images"].as_array().unwrap().len(), 8);
    let mut text = value;
    text.as_object_mut().unwrap().remove("images");
    assert!(text.to_string().len() <= 1024);
}

#[test]
fn a_spilled_result_names_where_the_whole_of_it_went_and_stays_in_budget() {
    let mut spilled = String::new();
    let value = bounded(json!({"value":"x".repeat(4000)}), 1024, &mut |text| {
        spilled = text.to_owned();
        Some("session:1:1".into())
    });
    assert_eq!(value["artifact"], "session:1:1");
    assert_eq!(value["originalBytes"], spilled.len());
    assert_eq!(
        serde_json::from_str::<Value>(&spilled).unwrap()["value"]
            .as_str()
            .unwrap()
            .len(),
        4000
    );
    assert!(value.to_string().len() <= 1024);
}

#[test]
fn total_budget_keeps_image_and_text_accounting_separate() {
    let image = "A".repeat(600);
    let value = bounded_to(
        json!({"value":{"pngBase64":image,"text":"x".repeat(4000)}}),
        4096,
        1024,
        &mut |_| None,
    );
    assert_eq!(value["images"][0]["pngBase64"], image);
    assert!(value.to_string().len() <= 1024);
    assert!(text_bytes(&value) < 400);
}
