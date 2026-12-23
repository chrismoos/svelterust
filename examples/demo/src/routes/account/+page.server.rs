use svelterust::prelude::*;

use crate::db::{Db, User};
use crate::routes::hooks_server::SESSION_COOKIE;

#[derive(Serialize, TS)]
pub struct PageData {
    user: User,
}

pub async fn load(
    svelterust::OptionalLocals(user): svelterust::OptionalLocals<User>,
) -> Result<PageData> {
    match user {
        Some(user) => Ok(PageData { user }),
        None => Err(redirect(303, "/login")),
    }
}

pub mod actions {
    use super::*;

    pub async fn logout(State(db): State<Db>, cookies: Cookies) -> Result<()> {
        if let Some(token) = cookies.get(SESSION_COOKIE) {
            db.end_session(&token);
        }
        cookies.delete(SESSION_COOKIE, None);
        Err(redirect(303, "/"))
    }
}
