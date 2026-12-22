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

/// The result of a batch whose every step answered `result`, and all that was
/// spilled of it.
fn batch_of(result: &Value, steps: usize, max_bytes: usize) -> (Value, Vec<Value>) {
    let mut spilled = Vec::new();
    let mut spill = |text: &str| {
        spilled.push(serde_json::from_str(text).unwrap());
        Some(format!("session:1:{}", spilled.len()))
    };
    let mut results = StepResults::new(max_bytes);
    for _ in 0..steps {
        results.push(result.clone(), usize::MAX, &mut spill);
    }
    assert_eq!(results.count(), steps);
    let value = results.take(true, false, &mut spill);
    assert_eq!(results.retained_bytes(), value.to_string().len());
    (value, spilled)
}

#[test]
fn batches_bound_combined_text_without_losing_retained_images() {
    let step = json!({"value":{"text":"x".repeat(500),"pngBase64":"AAAA"}});
    let (value, _) = batch_of(&step, 8, 4096);
    assert_eq!(value["truncated"], true);
    assert_eq!(value["images"].as_array().unwrap().len(), 8);
    let mut text = value;
    text.as_object_mut().unwrap().remove("images");
    assert!(text.to_string().len() <= 4096);
}

#[test]
fn the_steps_of_a_run_share_one_text_budget() {
    let mut results = StepResults::new(1024);
    for _ in 0..2 {
        results.push(json!({"value":"x".repeat(800)}), usize::MAX, &mut |_| None);
    }
    let retained = results.retained_bytes();
    let last = results.take(false, false, &mut |_| None);
    assert_eq!(last["truncated"], true);
    assert!(retained < 1024 + 256, "{retained}");
    assert_eq!(results.count(), 0);
}

#[test]
fn the_steps_of_a_run_share_what_a_message_can_carry() {
    // Just over half of what is left of a message once a batch of events has its room.
    let image = "a".repeat(7_844_000);
    let mut results = StepResults::new(1024);
    for _ in 0..2 {
        results.push(json!({"value":{"pngBase64":image}}), usize::MAX, &mut |_| None);
    }
    assert!(results.retained_bytes() < MAX_RESULT_BYTES);
    let batch = results.take(true, false, &mut |_| None);
    assert_eq!(batch["results"][0]["images"][0]["pngBase64"], image);
    assert_eq!(
        batch["results"][1]["value"],
        json!({"imageTruncated":true,"imageBytes":image.len()})
    );
}

#[test]
fn a_batch_says_whether_its_last_step_failed() {
    for stopped in [false, true] {
        let mut results = StepResults::new(1024);
        results.push(json!({"value":1}), usize::MAX, &mut |_| None);
        assert_eq!(
            results.take(true, stopped, &mut |_| None),
            json!({"results":[{"value":1}],"stoppedOnError":stopped})
        );
    }
}

#[test]
fn images_go_back_where_they_were_taken_from() {
    let shot =
        |data: &str| json!({"value":{"views":[{"pngBase64":data,"width":2},{"pngBase64":"BBBB"}],"imageIndex":9}});
    let result = bounded(shot("AAAA"), 1024, &mut |_| None);
    assert_eq!(result["value"]["views"][1]["imageIndex"], 1);
    assert_eq!(with_images(result), shot("AAAA"));

    let whole = json!({"results":vec![shot("CCCC"); 3],"stoppedOnError":false});
    let (result, spilled) = batch_of(&shot("CCCC"), 3, 4096);
    assert!(spilled.is_empty());
    assert_eq!(with_images(result), whole);
}

#[test]
fn a_cut_batch_gets_its_images_back_with_the_whole_of_its_text() {
    let step = json!({"value":{"text":"x".repeat(1000),"pngBase64":"AAAA"}});
    let (cut, mut spilled) = batch_of(&step, 4, 4200);
    assert_eq!(cut["truncated"], true);
    let mut whole = spilled.pop().unwrap();
    assert!(spilled.is_empty(), "a step was cut");
    whole["images"] = cut["images"].clone();
    assert_eq!(
        with_images(whole),
        json!({"results":vec![step; 4],"stoppedOnError":false})
    );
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
