// What `<select>` and `<option>` ask the document (`Document::chosen_options`
// and its neighbours); their members are in `boot/dom_api_boot.js`.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{
    Ctx, Result,
    prelude::{Func, Opt},
};

use crate::dom::{Document, NodeId};

pub(super) fn register(ctx: &Ctx<'_>, dom: &Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let of = NodeId::from_raw;

    // How many options, which one is at a number (-1: none), and the number of
    // one (-1: it has none; no option given: the first chosen one's). A page
    // asks them for one option after the other, so none makes a list.
    let document = dom.clone();
    globals.set(
        "__mb_select_count",
        Func::from(move |select: u32| document.borrow().select_options(of(select)).count() as u32),
    )?;
    let document = dom.clone();
    globals.set(
        "__mb_select_option_at",
        Func::from(move |select: u32, index: i32| -> i64 {
            let document = document.borrow();
            let index = usize::try_from(index).ok();
            let option = index.and_then(|i| document.select_options(of(select)).nth(i));
            option.map_or(-1, |option| i64::from(option.raw()))
        }),
    )?;
    let document = dom.clone();
    globals.set(
        "__mb_select_index_of",
        Func::from(move |select: u32, option: Opt<u32>| -> i32 {
            let document = document.borrow();
            let chosen = || document.chosen_options(of(select)).first().copied();
            let at = option.0.map(of).or_else(chosen).and_then(|option| {
                let mut options = document.select_options(of(select));
                options.position(|other| other == option)
            });
            at.map_or(-1, |at| at as i32)
        }),
    )?;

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
