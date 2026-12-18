//! Three-way merge of Spine's own files in `.spine/` (library, settings,
//! snippets, whiteboards), so that git never stops a pull, merge or rebase
//! over them. Spine registers itself as git's merge driver for those files
//! (`spine merge-json BASE OURS THEIRS`, see `git::Git::install_merge_driver`).
//!
//! Each side's changes since the common version are kept. Lists of objects
//! with an `id` (papers, boards, whiteboard items) are merged item by item;
//! an item both sides added under the same id keeps its id on their side and
//! gets a new one on ours. When both sides changed the same value in
//! different ways, this computer's (ours) wins, and an edit beats a deletion.

use serde_json::{Map, Value};

/// First argument of the merge driver command.
pub const DRIVER_ARG: &str = "merge-json";

/// Merge `ours` and `theirs`, both changed from `base` (None: the file was
/// added on both sides).
pub fn merge(base: Option<&Value>, ours: &Value, theirs: &Value) -> Value {
    let mut ids = IdSource::default();
    merge_value(base, Some(ours), Some(theirs), &mut ids).unwrap_or(Value::Null)
}

/// The same on file contents. None when one of them isn't JSON.
pub fn merge_text(base: Option<&str>, ours: &str, theirs: &str) -> Option<String> {
    let parse = |s: &str| serde_json::from_str::<Value>(s).ok();
    let base = match base {
        Some(b) if !b.trim().is_empty() => Some(parse(b)?),
        _ => None,
    };
    let merged = merge(base.as_ref(), &parse(ours)?, &parse(theirs)?);
    serde_json::to_string_pretty(&merged).ok()
}

/// `spine merge-json BASE OURS THEIRS`: git's merge driver. Writes the
/// result over OURS; exit code 0 when merged, 1 to let git report a
/// conflict (a file that isn't JSON).
pub fn driver(args: &[std::ffi::OsString]) -> i32 {
    let [base, ours, theirs] = args else {
        eprintln!("usage: spine merge-json BASE OURS THEIRS");
        return 2;
    };
    let read = |p| std::fs::read_to_string(p).ok();
    let (Some(o), Some(t)) = (read(ours), read(theirs)) else { return 1 };
    let Some(merged) = merge_text(read(base).as_deref(), &o, &t) else { return 1 };
    match std::fs::write(ours, merged + "\n") {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// Fresh ids for items both sides added under the same id.
#[derive(Default)]
struct IdSource {
    /// Per list: the next free id, past every id on either side.
    next: Option<u64>,
}

fn merge_value(base: Option<&Value>, ours: Option<&Value>, theirs: Option<&Value>, ids: &mut IdSource) -> Option<Value> {
    if ours == theirs {
        return ours.cloned();
    }
    if ours == base {
        return theirs.cloned();
    }
    if theirs == base {
        return ours.cloned();
    }
    match (ours, theirs) {
        (Some(Value::Object(o)), Some(Value::Object(t))) => {
            let b = base.and_then(Value::as_object);
            Some(Value::Object(merge_objects(b, o, t, ids)))
        }
        (Some(Value::Array(o)), Some(Value::Array(t))) if keyed(o) && keyed(t) => {
            let b = base.and_then(Value::as_array).filter(|b| keyed(b));
            Some(Value::Array(merge_lists(b.map(Vec::as_slice).unwrap_or(&[]), o, t, ids)))
        }
        // Changed here and deleted there (or the reverse): keep the change.
        (Some(o), None) => Some(o.clone()),
        (None, Some(t)) => Some(t.clone()),
        // Both changed it differently: this computer's version.
        (o, _) => o.cloned(),
    }
}

fn merge_objects(base: Option<&Map<String, Value>>, ours: &Map<String, Value>, theirs: &Map<String, Value>, ids: &mut IdSource) -> Map<String, Value> {
    let mut out = Map::new();
    let keys = ours.keys().chain(theirs.keys().filter(|k| !ours.contains_key(*k)));
    for k in keys {
        let b = base.and_then(|b| b.get(k));
        if let Some(v) = merge_value(b, ours.get(k), theirs.get(k), ids) {
            out.insert(k.clone(), v);
        }
    }
    // Keep a counter of ids ahead of every id in the lists next to it.
    if let Some(next) = out.get("next_id").and_then(Value::as_u64) {
        let highest = out.values().filter_map(Value::as_array).flatten().filter_map(id_of).max();
        let theirs_next = theirs.get("next_id").and_then(Value::as_u64).unwrap_or(0);
        let want = next.max(theirs_next).max(highest.map_or(0, |h| h + 1));
        out.insert("next_id".into(), Value::from(want));
    }
    out
}

fn id_of(v: &Value) -> Option<u64> {
    v.get("id").and_then(Value::as_u64)
}

/// A list whose items are objects with a numeric id.
fn keyed(list: &[Value]) -> bool {
    !list.is_empty() && list.iter().all(|v| id_of(v).is_some())
}

fn merge_lists(base: &[Value], ours: &[Value], theirs: &[Value], ids: &mut IdSource) -> Vec<Value> {
    let find = |list: &[Value], id: u64| list.iter().find(|v| id_of(v) == Some(id)).cloned();
    let highest = base.iter().chain(ours).chain(theirs).filter_map(id_of).max().unwrap_or(0);
    let saved = ids.next.replace(highest + 1);
    let mut out = Vec::new();
    let mut renumbered = Vec::new();
    // Their order, then what only ours has.
    for t in theirs {
        let id = id_of(t).unwrap_or_default();
        let b = find(base, id);
        let o = find(ours, id);
        if b.is_none()
            && let Some(o) = &o
            && o != t
        {
            // Both added a different item under this id: keep both.
            out.push(t.clone());
            renumbered.push(o.clone());
            continue;
        }
        if let Some(v) = merge_value(b.as_ref(), o.as_ref(), Some(t), ids) {
            out.push(v);
        }
    }
    for o in ours {
        let id = id_of(o).unwrap_or_default();
        if find(theirs, id).is_some() {
            continue;
        }
        // Gone on their side: deleted there unless it is new here.
        let b = find(base, id);
        if let Some(v) = merge_value(b.as_ref(), Some(o), None, ids) {
            out.push(v);
        }
    }
    for mut o in renumbered {
        let next = ids.next.unwrap_or(highest + 1);
        ids.next = Some(next + 1);
        o["id"] = Value::from(next);
        out.push(o);
    }
    ids.next = saved;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(base: Value, ours: Value, theirs: Value) -> Value {
        merge(Some(&base), &ours, &theirs)
    }

    #[test]
    fn keeps_both_sides_changes() {
        let base = json!({"main_file": "main.tex", "bib_file": "references.bib", "compile": {"engine": "Auto", "shell_escape": false}});
        let ours = json!({"main_file": "thesis.tex", "bib_file": "references.bib", "compile": {"engine": "Auto", "shell_escape": false}});
        let theirs = json!({"main_file": "main.tex", "bib_file": "refs.bib", "compile": {"engine": "Latexmk", "shell_escape": false}, "compile_open_file": true});
        assert_eq!(
            m(base, ours, theirs),
            json!({"main_file": "thesis.tex", "bib_file": "refs.bib", "compile": {"engine": "Latexmk", "shell_escape": false}, "compile_open_file": true})
        );
    }

    #[test]
    fn both_changed_the_same_value_ours_wins() {
        assert_eq!(m(json!({"a": 1}), json!({"a": 2}), json!({"a": 3})), json!({"a": 2}));
        // An edit beats a deletion, either way round.
        assert_eq!(m(json!({"a": 1, "b": 1}), json!({"a": 2}), json!({"b": 1})), json!({"a": 2}));
        assert_eq!(m(json!({"a": 1}), json!({}), json!({"a": 5})), json!({"a": 5}));
        // Deleted on one side, untouched on the other: deleted.
        assert_eq!(m(json!({"a": 1, "b": 2}), json!({"a": 1}), json!({"a": 1, "b": 2})), json!({"a": 1}));
    }

    #[test]
    fn papers_merge_one_by_one() {
        let paper = |id: u64, key: &str, notes: &str, opened: u32| json!({"id": id, "entry": {"key": key}, "notes": notes, "open_count": opened});
        let base = json!({"papers": [paper(1, "smith", "", 0), paper(2, "lee", "", 0)], "next_id": 3});
        // Here: read smith (open count), added a paper (id 3).
        let ours = json!({"papers": [paper(1, "smith", "", 4), paper(2, "lee", "", 0), paper(3, "kim", "mine", 0)], "next_id": 4});
        // There: wrote notes on smith, deleted lee, added a different paper as id 3.
        let theirs = json!({"papers": [paper(1, "smith", "good", 0), paper(3, "wu", "theirs", 0)], "next_id": 4});
        let merged = m(base, ours, theirs);
        assert_eq!(
            merged,
            json!({"papers": [paper(1, "smith", "good", 4), paper(3, "wu", "theirs", 0), paper(4, "kim", "mine", 0)], "next_id": 5}),
            "both edits of smith kept, lee deleted, both new papers kept with distinct ids"
        );
    }

    #[test]
    fn added_on_both_sides_and_text_errors() {
        // No common version: the file was created on both sides.
        assert_eq!(merge(None, &json!({"a": 1, "list": [{"id": 1}]}), &json!({"b": 2, "list": [{"id": 1}]})), json!({"a": 1, "list": [{"id": 1}], "b": 2}));
        assert!(merge_text(Some("{}"), "not json", "{}").is_none());
        let out = merge_text(Some(r#"{"a":1}"#), r#"{"a":2}"#, r#"{"a":1,"b":3}"#).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), json!({"a": 2, "b": 3}));
    }

    #[test]
    fn driver_writes_the_result_over_ours() {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n);
        std::fs::write(p("base"), r#"{"a": 1, "b": 1}"#).unwrap();
        std::fs::write(p("ours"), r#"{"a": 2, "b": 1}"#).unwrap();
        std::fs::write(p("theirs"), r#"{"a": 1, "b": 2}"#).unwrap();
        let args: Vec<std::ffi::OsString> = ["base", "ours", "theirs"].iter().map(|n| p(n).into_os_string()).collect();
        assert_eq!(driver(&args), 0);
        let out: Value = serde_json::from_str(&std::fs::read_to_string(p("ours")).unwrap()).unwrap();
        assert_eq!(out, json!({"a": 2, "b": 2}));
        std::fs::write(p("theirs"), "<<<<<<< not json").unwrap();
        assert_eq!(driver(&args), 1, "git reports a conflict instead");
    }
}
