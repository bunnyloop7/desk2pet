use crate::backend::MenuAction;
use crate::menu::MenuItem;

#[derive(Debug, Default)]
pub struct MenuCommands(Vec<MenuAction>);

impl MenuCommands {
    pub fn action(&self, id: u32) -> Option<MenuAction> {
        let index = (id as usize).checked_sub(1)?;
        self.0.get(index).cloned()
    }

    fn register(&mut self, action: Option<&MenuAction>) -> u32 {
        action.map_or(0, |action| {
            self.0.push(action.clone());
            self.0.len() as u32
        })
    }
}

pub trait MenuSink {
    type Menu;
    fn menu(&mut self) -> Self::Menu;
    fn command(&mut self, menu: &mut Self::Menu, item: &MenuItem, id: u32);
    fn submenu(&mut self, menu: &mut Self::Menu, item: &MenuItem, child: Self::Menu);
}

pub fn build_menu<S: MenuSink>(
    sink: &mut S,
    items: &[MenuItem],
    commands: &mut MenuCommands,
) -> S::Menu {
    let mut menu = sink.menu();
    for item in items {
        if item.children.is_empty() {
            let id = commands.register(item.action.as_ref());
            sink.command(&mut menu, item, id);
        } else {
            let child = build_menu(sink, &item.children, commands);
            sink.submenu(&mut menu, item, child);
        }
    }
    menu
}
