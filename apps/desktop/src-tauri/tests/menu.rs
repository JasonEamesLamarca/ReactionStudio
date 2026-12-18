//! The window menu (owner, 2026-12-17: "a drop down menu from the top using the traditional
//! File/edit/view/jobs/options menu structure").
use rs_app::menu::{MenuUpdate, en_labels, item_ids, table, validate_update};
use std::collections::{HashMap, HashSet};

#[test]
fn table_has_the_owners_menus_in_order() {
    let ids: Vec<String> = table().into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["file", "edit", "view", "record", "jobs", "options", "help"]);
}

#[test]
fn table_ids_are_unique() {
    let t = table();
    let mut seen = HashSet::new();
    for s in &t {
        assert!(seen.insert(s.id.clone()), "duplicate {}", s.id);
    }
    for id in item_ids(&t) {
        assert!(seen.insert(id.clone()), "duplicate {id}");
    }
}

#[test]
fn every_label_key_is_in_en_json() {
    let en = en_labels();
    for s in table() {
        assert!(en.contains_key(&s.label), "{} missing", s.label);
        for i in s.items.iter().filter(|i| !i.separator) {
            assert!(en.contains_key(&i.label), "{} missing", i.label);
        }
    }
}

#[test]
fn accelerators_use_a_modifier_or_a_function_key() {
    // single keys (R, Space…) stay with the page: a menu accelerator would fire while typing
    for s in table() {
        for i in s.items {
            if let Some(a) = i.accel {
                assert!(a.starts_with("CmdOrCtrl+") || a.starts_with('F'), "{a}");
            }
        }
    }
}

#[test]
fn update_accepts_known_ids() {
    let u = MenuUpdate {
        labels: HashMap::from([
            ("file".into(), "Archivo".into()),
            ("file.new".into(), "Nuevo".into()),
        ]),
        enabled: HashMap::from([("file.export".into(), false)]),
        checked: HashMap::from([("view.record".into(), true)]),
    };
    assert!(validate_update(&table(), &u).is_ok());
}

#[test]
fn update_rejects_unknown_ids() {
    let u = MenuUpdate {
        enabled: HashMap::from([("file.nope".into(), true)]),
        ..Default::default()
    };
    let e = validate_update(&table(), &u).unwrap_err();
    assert_eq!(e.code, "invalid");
    assert!(e.message.contains("file.nope"), "{}", e.message);
}

#[test]
fn update_rejects_checking_a_plain_item() {
    let u = MenuUpdate {
        checked: HashMap::from([("file.new".into(), true)]),
        ..Default::default()
    };
    assert!(validate_update(&table(), &u).is_err());
}

#[test]
fn update_rejects_empty_labels() {
    let u = MenuUpdate {
        labels: HashMap::from([("file".into(), " ".into())]),
        ..Default::default()
    };
    assert!(validate_update(&table(), &u).is_err());
}
