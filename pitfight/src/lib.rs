//! Browser binding for the same closed-decklist Pitfight played natively.
mod builds;
mod matches;
mod printings;
pub use matches::Battle;

use managym::pitfight;
use serde_json::json;
use wasm_bindgen::prelude::*;

// Pitfight uses the supplied seed. Never substitute browser entropy.
#[cfg(target_arch = "wasm32")]
mod entropy {
    fn unsupported(_: &mut [u8]) -> Result<(), getrandom::Error> {
        Err(getrandom::Error::UNSUPPORTED)
    }

    getrandom::register_custom_getrandom!(unsupported);
}

#[wasm_bindgen]
pub fn pool_json() -> String {
    let entries: Vec<_> = pitfight::pool()
        .map(|card| {
            json!({
                "oracleId": card.oracle_id,
                "name": card.name,
                "faces": card.faces().collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::Value::Array(entries).to_string()
}

#[test]
fn pool_preserves_printed_face_order_and_unique_oracle_ids() {
    let entries: Vec<serde_json::Value> = serde_json::from_str(&pool_json()).unwrap();
    let mut ids = std::collections::HashSet::new();
    assert_eq!(entries.len(), 250);
    for entry in &entries {
        assert!(ids.insert(entry["oracleId"].as_str().unwrap()));
    }
    assert!(entries.contains(&json!({
        "oracleId": "d6d72f5f-8f5d-4180-b514-f22ff5482902",
        "name": "Bonecrusher Giant",
        "faces": ["Bonecrusher Giant", "Stomp"],
    })));
}
