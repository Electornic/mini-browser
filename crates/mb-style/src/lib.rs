// CSS on top of mb-dom's tree:
//
//   css         (CSS parser → stylesheet AST, @media / @layer / @supports)
//   style       (cascade + computed values → StyledNode tree)
//   dom_select  (selectors::Element over the DOM — matches / closest)
//
// `pub(crate) use mb_dom::dom` keeps the `crate::dom::…` paths these modules
// had while they lived in mb-dom (round 5.5 split); the style tests also
// parse HTML through `crate::html`.
pub(crate) use mb_dom::dom;
#[cfg(test)]
pub(crate) use mb_dom::html;

pub mod css;
pub mod dom_select;
pub mod style;
