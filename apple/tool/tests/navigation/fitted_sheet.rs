use super::{duo_presentations, json, GuideSample, Result};
use serde_json::Value;

fn label<'a>(state: &'a Value, id: &str) -> &'a Value {
    state["labels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["testId"] == id)
        .unwrap_or_else(|| panic!("missing {id} at {}: {}", state["url"], state["refusal"]))
}

fn stable_fit(samples: &[GuideSample]) -> bool {
    let &[[x, y, w, h], [left, top, width, height]] = match samples {
        [sample] => sample,
        _ => return false,
    };
    width > 0.
        && height > 0.
        && (left - x).abs() <= 0.5
        && (top - y).abs() <= 0.5
        && (left + width - (x + w)).abs() <= 0.5
        && (-0.001..=1.001).contains(&(y + h - (top + height)))
}

#[test]
fn fitted_sheet_rejects_clipping_drift_and_a_second_bottom_inset() {
    let guide = [0., 0., 374., 455.];
    let fit = |height| [guide, [0., 0., 374., height]];
    assert!(stable_fit(&[fit(454.333)]));
    assert!(!stable_fit(&[fit(455.333)]));
    assert!(!stable_fit(&[fit(421.)]));
    assert!(!stable_fit(&[fit(455.), fit(454.333)]));
    assert!(!stable_fit(&[[guide, [0., 0., 450., 455.]]]));
}

pub(super) fn tracks_content() -> Result<()> {
    let route = "/safe-areas/sheet-fitted";
    let open = "Open the fitted sheet";
    let steps = [
        json!({"press": open}),
        json!({"wait-for-clock": "settle"}),
        json!({"check-safe-frame": "sheet-fitted-sheet"}),
        json!({"press": "More rows"}),
        json!({"wait-for-clock": "settle"}),
        json!({"check-safe-frame": "sheet-fitted-sheet"}),
        json!({"press": "Fewer rows"}),
        json!({"wait-for-clock": "settle"}),
        json!({"check-safe-frame": "sheet-fitted-sheet"}),
        json!({"press": "Done"}),
    ];
    let states = duo_presentations("Fitted", route, &steps)?;
    assert_eq!(states.len(), 11);
    for index in [0, 10] {
        assert_eq!(states[index]["url"], route);
        assert_eq!(states[index]["hits"][open], open);
        assert_eq!(states[index]["modalDepth"], 0);
    }
    assert!(!states[1]["sheetIdentity"].is_null());
    let height = |i: usize| states[i]["sheetBounds"][3].as_f64().unwrap();
    for i in [2, 3, 5, 6, 8, 9] {
        let state = &states[i];
        assert_eq!(state["windowBounds"], states[1]["windowBounds"]);
        let reading = label(state, "sheet-fitted-height")["text"]
            .as_str()
            .unwrap();
        assert_eq!(
            reading
                .split_whitespace()
                .last()
                .unwrap()
                .parse::<f64>()
                .unwrap(),
            height(i)
        );
        assert_eq!(state["url"], "/safe-areas/sheet-fitted/sheet");
        assert_eq!(state["modalDepth"], 1);
        assert_eq!(state["sheetIdentity"], states[1]["sheetIdentity"]);
        assert_eq!(state["stack"]["frame"], states[0]["stack"]["frame"]);
        for name in ["More rows", "Fewer rows", "Done"] {
            assert_eq!(state["hits"][name], name, "step {i}");
        }
        for suffix in [
            "allocation",
            "cqw-read",
            "cqh-read",
            "settled",
            "sheet-root-top",
            "sheet-root-left",
            "sheet-root-right",
            "sheet-root-bottom",
        ] {
            let id = format!("sheet-fitted-{suffix}-verdict");
            assert_eq!(label(state, &id)["text"], "holds", "step {i} {id}");
        }
        if i % 3 == 0 {
            for key in ["sheetFrame", "sheetGuide", "sheetBounds"] {
                assert_eq!(state[key], states[i - 1][key], "step {i} {key}");
            }
            let samples: Vec<GuideSample> =
                serde_json::from_value(states[i - 1]["safeFrames"].clone())?;
            assert!(stable_fit(&samples), "step {i}: {samples:?}");
            assert_eq!(states[i - 1]["safeFrames"][0][0], state["sheetGuide"]);
        }
    }
    assert!(height(5) > height(2), "no growth from {}", height(2));
    assert_eq!(height(8), height(2));
    Ok(())
}

pub(super) fn form_states(route: &str, open: &str) -> Result<Vec<Value>> {
    let sample = json!({"check-safe-frame":"results"});
    let steps = [
        json!({"press":open}),
        json!({"press":"Done"}),
        json!({"window-width":"1000","window-height":"520"}),
        json!({"press":"Show results"}),
        json!({"sheet-offset":"48"}),
        sample.clone(),
        json!({"window-width":"420"}),
        sample.clone(),
        json!({"window-width":"1000"}),
        sample,
        json!({"sheet-large":"yes"}),
        json!({"wait-for-clock":"settle"}),
        json!({"window-width":"1000","window-height":"1100"}),
        json!({"wait-for-clock":"settle"}),
        json!({"press":"Done"}),
        json!({"press":"Show results"}),
        json!({"sheet-large":"yes"}),
        json!({"wait-for-clock":"settle"}),
        json!({"press":"Done"}),
    ];
    let mut ordinary = duo_presentations("form", route, &steps)?;
    let states = ordinary.split_off(3);
    let mut sizes = Vec::new();
    for i in [2, 4, 6] {
        let state = &states[i];
        assert_eq!(state["url"], "/safe-areas/sheet-form/results");
        assert_eq!(state["formSheet"], true);
        assert_eq!(state["sheetIdentity"], states[2]["sheetIdentity"]);
        assert_eq!(state["sheetScrollY"], 48);
        let samples: Vec<GuideSample> = serde_json::from_value(state["safeFrames"].clone())?;
        assert!(stable_fit(&samples), "step {i}: {samples:?}");
        assert_eq!(state["sheetBounds"], states[i + 1]["sheetBounds"]);
        let width = state["sheetBounds"][2].as_f64().unwrap();
        let caption = label(state, "results-caption")["frame"][3]
            .as_f64()
            .unwrap();
        sizes.push((width, samples[0][0][3], caption));
    }
    assert_eq!(sizes[0].0, 640., "{sizes:?}");
    assert!(
        sizes[1].0 <= 420. && sizes[1].2 > sizes[0].2 && sizes[1].1 > sizes[0].1,
        "{sizes:?}"
    );
    assert_eq!(sizes[2], sizes[0]);
    // Large after a vertical resize must match a fresh presentation at that size.
    assert_eq!(states[11]["sheetIdentity"], states[2]["sheetIdentity"]);
    assert_eq!(states[11]["sheetScrollY"], 48);
    assert!(states[9]["sheetBounds"][3].as_f64().unwrap() > sizes[0].1);
    assert!(states[11]["sheetBounds"][3].as_f64().unwrap() > 520.);
    assert_eq!(states[11]["sheetBounds"], states[15]["sheetBounds"]);
    assert_eq!(states[16]["url"], route);
    Ok(ordinary)
}
