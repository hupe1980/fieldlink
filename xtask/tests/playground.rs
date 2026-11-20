//! Guards for the playground: catalogue text is never inserted as markup, the page
//! carries its content security policy, and every control is labelled.
//!
//! Each rule is a function from source text to violations, so the tests at the end can
//! show every rule failing on a bad snippet.

use std::fs;
use std::path::{Path, PathBuf};

const SCRIPT: &str = "site/static/playground/playground.js";
const TEMPLATES: &str = "site/templates";
const TEMPLATE: &str = "playground.html";

const POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self'; \
                      script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data:; \
                      base-uri 'none'\">";

/// Ways a script turns a string into markup or code.
const MARKUP_SINKS: [&str; 5] = [
    "innerHTML",
    "outerHTML",
    "insertAdjacentHTML",
    "document.write",
    "eval(",
];

/// The regions that announce a change: both answers and the compile errors.
const LIVE_REGIONS: [&str; 3] = ["eligible", "complete", "errors"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the workspace root")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = root().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The playground template and every template it extends or includes.
fn templates() -> Vec<(String, String)> {
    let mut pending = vec![TEMPLATE.to_owned()];
    let mut seen: Vec<(String, String)> = Vec::new();
    while let Some(name) = pending.pop() {
        if seen.iter().any(|(n, _)| *n == name) {
            continue;
        }
        let text = read(&format!("{TEMPLATES}/{name}"));
        for keyword in ["extends", "include"] {
            for (at, _) in text.match_indices(&format!("{{% {keyword} \"")) {
                let rest = &text[at..];
                let name = rest.split('"').nth(1).expect("a quoted template name");
                pending.push(name.to_owned());
            }
        }
        seen.push((name, text));
    }
    seen
}

/// Every start tag as `(offset, name, text between the name and the closing bracket)`.
fn start_tags(html: &str) -> Vec<(usize, String, &str)> {
    let mut tags = Vec::new();
    for (at, _) in html.match_indices('<') {
        let rest = &html[at + 1..];
        let name: String = rest
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let end = rest.find('>').unwrap_or(rest.len());
        tags.push((at, name.clone(), &rest[name.len()..end]));
    }
    tags
}

/// The value of an attribute written as `name="value"`.
fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let mut from = 0;
    while let Some(found) = attributes[from..].find(&needle) {
        let at = from + found;
        let boundary = attributes[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        let value = &attributes[at + needle.len()..];
        if boundary {
            return value.split('"').next();
        }
        from = at + needle.len();
    }
    None
}

fn markup_sinks(script: &str) -> Vec<String> {
    MARKUP_SINKS
        .iter()
        .filter(|sink| script.contains(**sink))
        .map(|sink| format!("the script uses `{sink}`"))
        .collect()
}

fn inline_code(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, name, attributes) in start_tags(html) {
        if name == "style" {
            found.push("a <style> element".to_owned());
        }
        if name == "script" {
            let after = &html[at..];
            let body = after
                .find('>')
                .map(|open| &after[open + 1..])
                .and_then(|rest| rest.find("</script").map(|close| &rest[..close]))
                .unwrap_or(after);
            if attribute(attributes, "src").is_none() || !body.trim().is_empty() {
                found.push("a <script> with a body or without src".to_owned());
            }
        }
        if attribute(attributes, "style").is_some() {
            found.push(format!("<{name}> has a style attribute"));
        }
        let handler = attributes.split_whitespace().any(|word| {
            word.split_once('=').is_some_and(|(key, _)| {
                key.len() > 2
                    && key.starts_with("on")
                    && key.bytes().all(|b| b.is_ascii_lowercase())
            })
        });
        if handler {
            found.push(format!("<{name}> has an event handler attribute"));
        }
    }
    found
}

fn foreign_urls(html: &str) -> Vec<String> {
    ["http://", "https://", "=\"//", "='//", "url(//"]
        .iter()
        .filter(|needle| html.contains(**needle))
        .map(|needle| format!("an absolute URL (`{needle}`)"))
        .collect()
}

fn positive_tabindex(html: &str) -> Vec<String> {
    start_tags(html)
        .into_iter()
        .filter_map(|(_, name, attributes)| {
            let value = attribute(attributes, "tabindex")?;
            (value.trim().parse::<i32>().unwrap_or(1) > 0)
                .then(|| format!("<{name}> has tabindex=\"{value}\""))
        })
        .collect()
}

fn unlabelled_controls(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (at, name, attributes) in start_tags(html) {
        if !matches!(name.as_str(), "input" | "textarea" | "select") {
            continue;
        }
        if attribute(attributes, "type") == Some("hidden") {
            continue;
        }
        let named = ["aria-label", "aria-labelledby"]
            .iter()
            .any(|a| attribute(attributes, a).is_some_and(|v| !v.trim().is_empty()));
        let id = attribute(attributes, "id");
        let referenced = id.is_some_and(|id| html.contains(&format!("for=\"{id}\"")));
        let before = &html[..at];
        let wrapped = match (before.rfind("<label"), before.rfind("</label")) {
            (Some(open), Some(close)) => open > close,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if !(named || referenced || wrapped) {
            found.push(format!("<{name} id=\"{}\"> has no label", id.unwrap_or("")));
        }
    }
    found
}

fn silent_regions(html: &str) -> Vec<String> {
    LIVE_REGIONS
        .iter()
        .filter(|id| {
            !start_tags(html).into_iter().any(|(_, _, attributes)| {
                attribute(attributes, "id") == Some(**id)
                    && attribute(attributes, "aria-live") == Some("polite")
            })
        })
        .map(|id| format!("#{id} is not an aria-live=\"polite\" region"))
        .collect()
}

fn assert_clean(what: &str, violations: &[String]) {
    assert!(violations.is_empty(), "{what}: {}", violations.join("; "));
}

#[test]
fn script_never_writes_markup() {
    assert_clean(SCRIPT, &markup_sinks(&read(SCRIPT)));
}

#[test]
fn page_carries_the_policy() {
    let page = read(&format!("{TEMPLATES}/{TEMPLATE}"));
    assert!(
        page.contains(POLICY),
        "{TEMPLATE} lacks the content security policy"
    );
}

#[test]
fn page_and_its_parents_have_no_inline_code() {
    for (name, text) in templates() {
        assert_clean(&name, &inline_code(&text));
    }
}

#[test]
fn page_loads_nothing_from_another_origin() {
    let page = read(&format!("{TEMPLATES}/{TEMPLATE}"));
    assert_clean(TEMPLATE, &foreign_urls(&page));
}

#[test]
fn page_is_keyboard_ordered_labelled_and_announced() {
    let page = read(&format!("{TEMPLATES}/{TEMPLATE}"));
    assert_clean(TEMPLATE, &positive_tabindex(&page));
    assert_clean(TEMPLATE, &unlabelled_controls(&page));
    assert_clean(TEMPLATE, &silent_regions(&page));
}

#[test]
fn every_rule_can_fail() {
    for sink in MARKUP_SINKS {
        assert_eq!(
            markup_sinks(&format!("node.{sink} = label;")).len(),
            1,
            "{sink}"
        );
    }
    for bad in [
        "<script>alert(1)</script>",
        "<script src=\"a.js\">alert(1)</script>",
        "<style>p { color: red }</style>",
        "<p style=\"color: red\">x</p>",
        "<button onclick=\"go()\">x</button>",
    ] {
        assert!(!inline_code(bad).is_empty(), "{bad}");
    }
    assert!(inline_code("<script type=\"module\" src=\"a.js\"></script>").is_empty());
    assert!(inline_code("<input id=\"on\" type=\"date\">").is_empty());

    for bad in [
        "<script src=\"https://cdn.example/a.js\"></script>",
        "<link rel=\"stylesheet\" href=\"//cdn.example/a.css\">",
    ] {
        assert!(!foreign_urls(bad).is_empty(), "{bad}");
    }

    assert!(!positive_tabindex("<div tabindex=\"3\"></div>").is_empty());
    assert!(positive_tabindex("<h3 tabindex=\"-1\"></h3><div tabindex=\"0\"></div>").is_empty());

    assert!(!unlabelled_controls("<label>a</label><input id=\"a\" type=\"text\">").is_empty());
    assert!(!unlabelled_controls("<textarea id=\"t\"></textarea>").is_empty());
    for good in [
        "<label for=\"a\">a</label><input id=\"a\" type=\"text\">",
        "<label><input type=\"checkbox\"> a</label>",
        "<select aria-label=\"a\"></select>",
    ] {
        assert!(unlabelled_controls(good).is_empty(), "{good}");
    }

    let quiet = "<div id=\"eligible\"></div><div id=\"complete\" aria-live=\"polite\"></div>";
    assert_eq!(silent_regions(quiet).len(), 2);
}
