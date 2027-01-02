// Web data objects (compat round 7 stage 2 — docs/compat-round7.md "2단계"):
// `Blob` / `File` (2a), `FormData` (2b). naver's body modules statically
// import a logger that touches these while it is evaluated — without them
// the module graph failed and the page body never ran
// (docs/live-qa-2026-12-06.md §1).
//
// Pure JS over the bootstrap's own `TextEncoder` / `TextDecoder`, so it
// registers after `platform.rs`. One DOM hook: `new FormData(form)` reads
// the form data set the submission path builds (`state::collect_form_data`
// — round 7 1a), so a script sees what a submit would send.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, TypedArray, convert::List, prelude::Func};

use super::util::Text;
use crate::dom::{Document, NodeId};

/// `new FormData(form, submitter)`'s checks and entries: (0 ok · 1 `form`
/// is not a `<form>` · 2 `submitter` is not a submit button · 3 the
/// submitter's form owner is another form, flat name/value pairs).
fn form_data_set(document: &Document, form: u32, submitter: i32) -> (u32, Vec<String>) {
    let form = NodeId::from_raw(form);
    if document
        .element_data(form)
        .is_none_or(|e| e.tag_name != "form")
    {
        return (1, Vec::new());
    }
    let submitter = match u32::try_from(submitter) {
        Ok(raw) => {
            let id = NodeId::from_raw(raw);
            if !document
                .element_data(id)
                .is_some_and(super::activation::is_submit_button)
            {
                return (2, Vec::new());
            }
            if super::activation::form_owner(document, id) != Some(form) {
                return (3, Vec::new());
            }
            Some(id)
        }
        Err(_) => None,
    };
    let pairs = crate::state::collect_form_data(document, form, submitter);
    (0, pairs.into_iter().flat_map(|(n, v)| [n, v]).collect())
}

pub(super) fn register_web_data<'js>(ctx: &Ctx<'js>, dom: Rc<RefCell<Document>>) -> Result<()> {
    ctx.globals().set(
        "__mb_form_data_set",
        Func::from(
            move |form: u32, submitter: i32| -> List<(u32, Vec<String>)> {
                List(form_data_set(&dom.borrow(), form, submitter))
            },
        ),
    )?;
    // A text's bytes, or those of a byte string (a char for each).
    ctx.globals().set(
        "__mb_bytes_of",
        Func::from(|ctx: Ctx<'js>, Text(text): Text, is_bytes: bool| {
            let bytes: Vec<u8> = match is_bytes {
                true => text.chars().map(|ch| ch as u8).collect(),
                false => text.into_bytes(),
            };
            TypedArray::new(ctx, bytes)
        }),
    )?;
    ctx.eval::<(), _>(WEB_DATA_BOOT)?;
    Ok(())
}

const WEB_DATA_BOOT: &str = include_str!("boot/web_data_boot.js");
