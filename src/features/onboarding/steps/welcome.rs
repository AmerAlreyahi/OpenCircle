//! Welcome (step 2): what OpenCircle does, then Settings' Keep up to date row
//! (the Snap choice lives in Settings > Circle to Search).
use crate::t;
use iced::widget::{Space, column};
use iced::{Element, Fill};

use super::super::flow::{Message, State};
use crate::features::settings::rows;

/// The logo's size in the card (`w-12`, its tile's inside).
const LOGO: f32 = 40.0;

pub fn view(state: &State) -> Element<'_, Message> {
    let s = &state.settings;
    column![
        super::logo_card(LOGO, t!(o_title), t!(o_welcome_desc), None,),
        Space::new().height(Fill),
        // the Store copy has no switch: the Store updates it
        Element::from(if crate::shared::platform::package::packaged() {
            column![]
        } else {
            column![rows::update_row(s)]
        })
        .map(Message::Settings),
    ]
    .into()
}
