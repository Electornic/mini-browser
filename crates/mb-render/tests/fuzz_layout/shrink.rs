use super::*;

// ----------------------------------------------------------- shrinking ----

/// Every case one step smaller than `case`: one node removed, one node
/// replaced by its children (unwrapping), one inline declaration, one rule
/// or one rule declaration removed. Order = biggest cuts first.
pub(super) fn smaller_variants(case: &Case) -> Vec<Case> {
    let mut out = Vec::new();
    for i in 0..case.rules.len() {
        let mut c = case.clone();
        c.rules.remove(i);
        out.push(c);
    }
    let paths = node_paths(&case.body);
    for path in &paths {
        let mut c = case.clone();
        remove_at(&mut c.body, path);
        out.push(c);
    }
    for path in &paths {
        let mut c = case.clone();
        if unwrap_at(&mut c.body, path) {
            out.push(c);
        }
    }
    for (ri, rule) in case.rules.iter().enumerate() {
        for di in 0..rule.decls.len() {
            let mut c = case.clone();
            c.rules[ri].decls.remove(di);
            if c.rules[ri].decls.is_empty() {
                c.rules.remove(ri);
            }
            out.push(c);
        }
    }
    for path in &paths {
        let count = element_at(&case.body, path).map_or(0, |el| el.style.len() + el.attrs.len());
        for k in 0..count {
            let mut c = case.clone();
            if let Some(el) = element_at_mut(&mut c.body, path) {
                if k < el.style.len() {
                    el.style.remove(k);
                } else {
                    el.attrs.remove(k - el.style.len());
                }
            }
            out.push(c);
        }
    }
    for path in &paths {
        // Shorten text nodes (halve them).
        if let Some(Node::Text(t)) = node_at(&case.body, path)
            && t.chars().count() > 1
        {
            let mut c = case.clone();
            if let Some(Node::Text(t)) = node_at_mut(&mut c.body, path) {
                let half = t.chars().count() / 2;
                *t = t.chars().take(half).collect();
            }
            out.push(c);
        }
    }
    out
}

fn node_paths(nodes: &[Node]) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    fn walk(nodes: &[Node], prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (i, node) in nodes.iter().enumerate() {
            prefix.push(i);
            out.push(prefix.clone());
            if let Node::Element(el) = node {
                walk(&el.children, prefix, out);
            }
            prefix.pop();
        }
    }
    walk(nodes, &mut Vec::new(), &mut out);
    out
}

fn node_at<'a>(nodes: &'a [Node], path: &[usize]) -> Option<&'a Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get(*first)?;
    if rest.is_empty() {
        return Some(node);
    }
    match node {
        Node::Element(el) => node_at(&el.children, rest),
        Node::Text(_) => None,
    }
}

fn node_at_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> Option<&'a mut Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get_mut(*first)?;
    if rest.is_empty() {
        return Some(node);
    }
    match node {
        Node::Element(el) => node_at_mut(&mut el.children, rest),
        Node::Text(_) => None,
    }
}

fn element_at<'a>(nodes: &'a [Node], path: &[usize]) -> Option<&'a Element> {
    match node_at(nodes, path)? {
        Node::Element(el) => Some(el),
        Node::Text(_) => None,
    }
}

fn element_at_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> Option<&'a mut Element> {
    match node_at_mut(nodes, path)? {
        Node::Element(el) => Some(el),
        Node::Text(_) => None,
    }
}

fn siblings_mut<'a>(nodes: &'a mut Vec<Node>, parent: &[usize]) -> Option<&'a mut Vec<Node>> {
    if parent.is_empty() {
        return Some(nodes);
    }
    match node_at_mut(nodes, parent)? {
        Node::Element(el) => Some(&mut el.children),
        Node::Text(_) => None,
    }
}

fn remove_at(nodes: &mut Vec<Node>, path: &[usize]) {
    let (last, parent) = path.split_last().expect("non-empty path");
    if let Some(list) = siblings_mut(nodes, parent)
        && *last < list.len()
    {
        list.remove(*last);
    }
}

/// Replace the element at `path` by its children. False for text / leaves.
fn unwrap_at(nodes: &mut Vec<Node>, path: &[usize]) -> bool {
    let (last, parent) = path.split_last().expect("non-empty path");
    let Some(list) = siblings_mut(nodes, parent) else {
        return false;
    };
    match list.get(*last) {
        Some(Node::Element(el)) if !el.children.is_empty() => {}
        _ => return false,
    }
    let Node::Element(el) = list.remove(*last) else {
        unreachable!("checked above");
    };
    for (offset, child) in el.children.into_iter().enumerate() {
        list.insert(*last + offset, child);
    }
    true
}

/// Greedy delta-debugging: take the first smaller variant that still fails
/// with the same kind, repeat until no variant does (or the step budget).
pub(super) fn shrink(
    case: &Case,
    kind: &Kind,
    hard: Duration,
    slow: Option<Duration>,
) -> (Case, Failure) {
    let mut current = case.clone();
    let mut failure = judge_timed(&current, hard, slow)
        .0
        .expect_err("shrink starts from a failing case");
    let mut steps = 0;
    'outer: while steps < 20_000 {
        for candidate in smaller_variants(&current) {
            steps += 1;
            if let Err(f) = judge_timed(&candidate, hard, slow).0
                && f.kind == *kind
            {
                current = candidate;
                failure = f;
                continue 'outer;
            }
        }
        break;
    }
    (current, failure)
}
