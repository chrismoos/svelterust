use svelterust::prelude::*;

use crate::db::Db;
use crate::routes::hooks_server::SESSION_COOKIE;

pub mod actions {
    use super::*;

    #[derive(Deserialize)]
    pub struct Credentials {
        name: String,
        password: String,
    }

    #[derive(Serialize, TS)]
    pub struct LoginFailure {
        name: String,
        incorrect: bool,
    }

    pub async fn default(
        State(db): State<Db>,
        cookies: Cookies,
        Form(input): Form<Credentials>,
    ) -> ActionResult<(), LoginFailure> {
        if input.name.trim().is_empty() || input.password != "hunter2" {
            return Err(fail(
                400,
                LoginFailure {
                    name: input.name,
                    incorrect: true,
                },
            ));
        }
        let token = db.create_session(input.name.trim());
        cookies.set(SESSION_COOKIE, token, CookieOptions::default());
        Err(redirect(303, "/account").into())
    }
}
