//! `document.createNodeIterator` while nodes disappear (DOM §6.1): what cleans foreign HTML
//! removes nodes as it goes, and must still see every node after them.
mod support;

const PAGE: &str = "<div id=r><i>1</i><b><u>2</u></b><s>3</s><em>4</em></div><p>after</p>";

fn check(script: &str, wanted: &str) {
    let server = support::Server::new(|_| support::Reply::html(PAGE));
    let engine = support::engine();
    let mut view = support::open(&engine, &server.url("localhost", "/"));
    let script = format!(
        "(() => {{ const r = document.getElementById('r'), names = []; const visit = (filter) => document.createNodeIterator(r, NodeFilter.SHOW_ELEMENT, filter); {script} }})()"
    );
    assert_eq!(
        view.evaluate_json(&script).as_deref(),
        Ok(wanted),
        "{script}"
    );
}

#[test]
fn removing_the_current_node_does_not_end_the_visit() {
    for remove in [
        "n.remove()",
        "n.replaceWith('x')",
        "n.outerHTML = 'x'",
        "n.parentNode.removeChild(n)",
    ] {
        check(
            &format!(
                "const it = visit(); let n = it.nextNode(); while ((n = it.nextNode())) {{ names.push(n.localName); if (n !== r) {remove}; }} return names.join() + r.children.length;"
            ),
            "\"i,b,s,em0\"",
        );
    }
}
#[test]
fn nodes_that_replace_the_children_are_not_lost() {
    check(
        "const it = visit(); let n; while ((n = it.nextNode())) { names.push(n.localName); if (n.localName === 'b') n.innerHTML = '<a></a>'; if (n.localName === 'a') r.textContent = ''; } return names.join();",
        "\"div,i,b,a\"",
    );
}
#[test]
fn the_position_follows_the_standard() {
    check(
        "const it = visit(); it.nextNode(); it.nextNode(); it.nextNode(); it.nextNode(); const u = it.referenceNode; u.parentNode.remove(); return [u.localName, it.referenceNode.data, it.pointerBeforeReferenceNode, it.nextNode().localName, it.previousNode().localName, it.previousNode().localName, it.root === r, it.whatToShow];",
        "[\"u\",\"1\",false,\"s\",\"s\",\"i\",true,1]",
    );
    check(
        "const it = visit((n) => n.localName === 'b' ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT); let n; while ((n = it.nextNode())) names.push(n.localName); while ((n = it.previousNode())) names.push(n.localName); return names.join();",
        "\"div,i,u,s,em,em,s,u,i,div\"",
    );
}
