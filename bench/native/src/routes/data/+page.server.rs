use svelterust::prelude::*;

/// Must match the rows in bench/shared/rows.ts.
#[derive(Serialize, TS)]
pub struct Row {
    id: u32,
    name: String,
    email: String,
    score: u32,
    tags: Vec<String>,
}

#[derive(Serialize, TS)]
pub struct PageData {
    rows: Vec<Row>,
}

const DATA_ROWS: u32 = 2000;
const SCORE_MODULUS: u32 = 1000;
const SCORE_STEP: u32 = 7919;
const TAG_GROUPS: [u32; 2] = [5, 7];

pub async fn load() -> Result<PageData> {
    let rows = (0..DATA_ROWS)
        .map(|i| Row {
            id: i,
            name: format!("User {i}"),
            email: format!("user{i}@example.com"),
            score: (i * SCORE_STEP) % SCORE_MODULUS,
            tags: TAG_GROUPS.iter().map(|g| format!("t{}", i % g)).collect(),
        })
        .collect();
    Ok(PageData { rows })
}
