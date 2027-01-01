// What `<select>` and `<option>` ask the document (`Document::chosen_options`
// and its neighbours); their members are in `boot/dom_api_boot.js`.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId};

pub(super) fn register(ctx: &Ctx<'_>, dom: &Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let of = NodeId::from_raw;

    // `selectedIndex = n`: the option of that number and no other.
    let document = dom.clone();
    globals.set(
        "__mb_select_choose",
        Func::from(move |select: u32, index: i32| {
            let mut document = document.borrow_mut();
            let index = usize::try_from(index).ok();
            let option = index.and_then(|i| document.select_options(of(select)).nth(i));
            document.choose_option(of(select), option);
        }),
    )?;
    let document = dom.clone();
    globals.set(
        "__mb_option_select",
        Func::from(move |option: u32, on: bool| {
            document.borrow_mut().set_option_selected(of(option), on);
        }),
    )?;
    let document = dom.clone();
    globals.set(
        "__mb_option_selected",
        Func::from(move |option: u32| -> bool { document.borrow().is_chosen(of(option)) }),
    )?;
    // Its select, or -1.
    let document = dom.clone();
    globals.set(
        "__mb_option_owner",
        Func::from(move |option: u32| -> i64 {
            let select = document.borrow().select_of(of(option));
            select.map_or(-1, |select| i64::from(select.raw()))
        }),
    )?;
    let document = dom.clone();
    globals.set(
        "__mb_option_text",
        Func::from(move |option: u32| -> String { document.borrow().option_text(of(option)) }),
    )?;
    Ok(())
}
