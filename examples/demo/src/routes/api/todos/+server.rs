use svelterust::prelude::*;

use crate::db::{Db, Todo};

#[derive(Deserialize)]
pub struct NewTodo {
    text: String,
}

#[allow(non_snake_case)]
pub async fn GET(State(db): State<Db>) -> Json<Vec<Todo>> {
    Json(db.todos())
}

#[allow(non_snake_case)]
pub async fn POST(
    State(db): State<Db>,
    Json(input): Json<NewTodo>,
) -> Result<(StatusCode, Json<Todo>)> {
    if input.text.trim().is_empty() {
        return Err(error(400, "text is required"));
    }
    Ok((StatusCode::CREATED, Json(db.add_todo(input.text.trim()))))
}
