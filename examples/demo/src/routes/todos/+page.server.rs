use svelterust::prelude::*;

use crate::db::{Db, Todo};

#[derive(Serialize, TS)]
pub struct PageData {
    todos: Vec<Todo>,
}

pub async fn load(State(db): State<Db>, depends: Depends) -> Result<PageData> {
    depends.on("app:todos");
    Ok(PageData { todos: db.todos() })
}

pub mod actions {
    use super::*;

    #[derive(Deserialize)]
    pub struct NewTodo {
        text: String,
    }

    #[derive(Deserialize)]
    pub struct TodoId {
        id: u32,
    }

    #[derive(Serialize, TS)]
    pub struct CreateFailure {
        text: String,
        missing: bool,
        too_long: bool,
    }

    #[derive(Serialize, TS)]
    pub struct Created {
        created: Todo,
    }

    const MAX_LENGTH: usize = 80;

    pub async fn create(
        State(db): State<Db>,
        Form(input): Form<NewTodo>,
    ) -> ActionResult<Created, CreateFailure> {
        let text = input.text.trim().to_owned();
        if text.is_empty() || text.chars().count() > MAX_LENGTH {
            return Err(fail(
                400,
                CreateFailure {
                    missing: text.is_empty(),
                    too_long: text.chars().count() > MAX_LENGTH,
                    text,
                },
            ));
        }
        Ok(Created {
            created: db.add_todo(&text),
        })
    }

    pub async fn toggle(State(db): State<Db>, Form(input): Form<TodoId>) -> Result<()> {
        if !db.toggle_todo(input.id) {
            return Err(error(404, "No such todo"));
        }
        Ok(())
    }

    pub async fn delete(State(db): State<Db>, Form(input): Form<TodoId>) -> Result<()> {
        db.delete_todo(input.id);
        Ok(())
    }
}
