use svelterust::OptionalLocals;
use svelterust::prelude::*;

use crate::db::User;

#[derive(Serialize)]
pub struct WhoAmI {
    name: Option<String>,
    route: Option<String>,
}

/// `request_event()` works in any function that a handler calls.
fn current_route() -> Option<String> {
    svelterust::request_event().and_then(|e| e.route_id())
}

#[allow(non_snake_case)]
pub async fn GET(OptionalLocals(user): OptionalLocals<User>) -> Json<WhoAmI> {
    Json(WhoAmI {
        name: user.map(|u| u.name),
        route: current_route(),
    })
}
