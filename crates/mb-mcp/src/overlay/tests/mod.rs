use super::*;

use mb_agent::Role;

use mb_page::chrome::accessory_rect;

mod badges;
mod cards;
mod menu_pills;
mod views;

fn element(id: u32, y: f32) -> ElementObservation {
    ElementObservation {
        id: NodeId::from_raw(id),
        role: Role::Button,
        name: "x".into(),
        field: None,
        value: None,
        checked: None,
        href: None,
        flags: Vec::new(),
        rect: Rect {
            x: 10.0,
            y,
            width: 80.0,
            height: 20.0,
        },
    }
}

fn badge_texts(commands: &[DisplayCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

fn page() -> Rect {
    page_area(900, 700)
}

fn centre(b: &Button) -> (f32, f32) {
    (
        b.rect.x + b.rect.width / 2.0,
        b.rect.y + b.rect.height / 2.0,
    )
}

fn controls(menu: &Menu) -> Vec<Control> {
    menu.buttons
        .iter()
        .filter_map(|b| match b.action {
            PanelAction::Control(c) => Some(c),
            _ => None,
        })
        .collect()
}
