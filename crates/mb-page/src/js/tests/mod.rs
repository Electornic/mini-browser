use super::*;

use crate::dom::Document;

mod basics;
mod dom_bridge;
mod fetch_xhr;
mod limits;
mod mutation;
mod prototypes_geometry;
mod spa;
mod storage_timers_events;
mod survey_hooks;
mod web_data;

fn fresh() -> JsRuntime {
    let dom = Rc::new(RefCell::new(Document::new()));
    JsRuntime::new(dom)
}

fn rt_with_html(source: &str) -> JsRuntime {
    let document = crate::html::parse(source).unwrap();
    let dom = Rc::new(RefCell::new(document));
    JsRuntime::new(dom)
}

fn id_to_node(rt: &JsRuntime, target_id: &str) -> NodeId {
    let dom = rt.dom_handle();
    let dom_ref = dom.borrow();
    fn walk(d: &Document, n: NodeId, target_id: &str) -> Option<NodeId> {
        let node = d.get(n)?;
        if let NodeType::Element(e) = &node.node_type
            && e.attributes.get("id").is_some_and(|v| v == target_id)
        {
            return Some(n);
        }
        for child in &node.children {
            if let Some(f) = walk(d, *child, target_id) {
                return Some(f);
            }
        }
        None
    }
    for &root in dom_ref.roots() {
        if let Some(found) = walk(&dom_ref, root, target_id) {
            return found;
        }
    }
    panic!("id `{target_id}` not found in DOM");
}
