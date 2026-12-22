use super::*;

/// Returns a PNG payload just past half of `MAX_RESULT_BYTES` so two steps
/// distinguish `MAX_RESULT_BYTES` with `- MAX_BATCH * 256` from `+`.
#[route("Fixture.Editor.Session.HalfResultImage", scope = "session")]
fn half_result_image() -> Value {
    json!({"pngBase64": "A".repeat(7_844_000)})
}

#[test]
fn batch_result_budget_caps_retained_images_across_steps() {
    let services = fixture();
    let submitted = invoke(
        &services,
        "run",
        json!({"batch":[
            {"operation":"Fixture.Editor.Session.HalfResultImage"},
            {"operation":"Fixture.Editor.Session.HalfResultImage"}
        ]}),
    );
    assert!(submitted.is_success(), "{submitted:?}");
    let job = finish(&services, serde_json::to_value(submitted.value).unwrap());
    assert_eq!(job["status"], "succeeded", "{job}");

    let results = job["result"]["results"].as_array().expect("batch results array");
    assert_eq!(results.len(), 2, "{results:?}");
    assert_eq!(
        results[0]["images"].as_array().map(Vec::len),
        Some(1),
        "first step must keep its image under MAX_RESULT_BYTES"
    );
    assert!(results[0]["value"].get("imageTruncated").is_none(), "{results:?}");
    assert_eq!(
        results[1]["value"]["imageTruncated"], true,
        "second step must truncate its image once retained bytes pass MAX_RESULT_BYTES"
    );
    assert!(results[1].get("images").is_none(), "{results:?}");
    services.shutdown_with_host();
}
