use std::{io::Cursor, os::windows::fs::OpenOptionsExt};

use calamine::{Data, Reader, SheetVisible, Xlsx};

use super::*;
use crate::{
    import::{self, Parsed},
    model::{List, ListKind, Order, Product, Store, TotalColumn},
    report::ProductColumns,
    sample,
};

#[test]
fn filtered_workbook_keeps_numbers_and_separates_specials() {
    let mut data = sample::workspace();
    data.orders.clear();
    data.stores[0].specials_group = Some("Coast".into());
    data.stores[2].specials_group = Some("Coast".into());
    data.stores[3].specials_group = Some("Coast".into());
    data.lists[2].kind = ListKind::Packing {
        shortage: true,
        special_marker: "*".into(),
        marker_style: crate::model::MarkerStyle {
            bold: true,
            italic: false,
            highlight: true,
        },
    };
    let options = PrintOptions {
        hide_unordered_products: true,
        hide_inactive_stores: true,
        ..PrintOptions::default()
    };
    assert!(workbook::build(&data, &options).is_err());
    data.set_order(
        1,
        1,
        Order {
            quantity: 7,
            special: false,
        },
    );
    data.set_order(
        2,
        1,
        Order {
            quantity: 3,
            special: true,
        },
    );
    data.set_order(
        3,
        17,
        Order {
            quantity: 4,
            special: true,
        },
    );
    let bytes = workbook::build(&data, &options).unwrap();
    let mut book = Xlsx::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(
        book.sheet_names(),
        [
            "Master List",
            "Inside List",
            "Backroom List",
            "Harbour",
            "Hilltop",
            "Market",
            snapshot::TAB,
        ]
    );
    assert_eq!(
        book.sheets_metadata().last().unwrap().visible,
        SheetVisible::Hidden
    );
    let master = book.worksheet_range("Master List").unwrap();
    assert_eq!(master.height(), 3);
    assert_eq!(master[(1, 0)], "Country sourdough");
    assert_eq!(master[(1, 1)], 7.0);
    assert_eq!(master[(1, 2)], 3.0);
    assert_eq!(master[(1, 3)], 10.0);
    assert_eq!(master[(2, 3)], 10.0);
    let store = book.worksheet_range("Hilltop").unwrap();
    assert_eq!(store[(1, 1)], Data::Empty);
    assert_eq!(store[(1, 2)], 3.0);
    assert_eq!(store[(2, 0)], "Bread bags · small");
    let inside = book.worksheet_range("Inside List").unwrap();
    assert_eq!(inside.width(), 3);
    assert_eq!(inside[(0, 2)], "Hilltop");
    assert_eq!(inside[(1, 2)], 3.0);
    let back = book.worksheet_range("Backroom List").unwrap();
    assert_eq!(back[(0, 1)], "Market");
    assert_eq!(back[(1, 1)], 4.0);
    assert_eq!(back[(0, 2)], "Short");
    assert_eq!(back[(1, 2)], Data::Empty);
    // Calamine returns the numeric cells without their display formats.
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = |name: &str| std::io::read_to_string(archive.by_name(name).unwrap()).unwrap();
    let styles = xml("xl/styles.xml");
    assert!(styles.contains(r#"fgColor rgb="FFFFEF66""#));
    for (tab, marker, toggle) in [(2, "SP", "&amp;I"), (3, "*", "&amp;B")] {
        assert!(styles.contains(&format!("0&quot; {marker}&quot;")));
        let sheet = xml(&format!("xl/worksheets/sheet{tab}.xml"));
        assert!(sheet.contains(&format!("&amp;L{toggle}{marker}{toggle} = on special")));
    }
    let restored = reimport(&bytes, "filtered").unwrap();
    assert_eq!(restored.lists, data.lists);
    assert_eq!(
        restored.products,
        [data.products[0].clone(), data.products[16].clone()]
    );
    assert_eq!(restored.stores, data.stores[..3]);
    assert!(restored.orders.is_empty());
}

#[test]
fn reserved_and_colliding_tabs_are_safe_and_names_are_literal() {
    let mut data = sample::workspace();
    data.orders.clear();
    data.products[0].name = "=1+2".into();
    for (id, name) in [
        (4, "North/West".into()),
        (5, "North:West".into()),
        (6, "😀".repeat(40)),
    ] {
        data.lists.push(List::packing(id, name, false));
        data.products[0].lists.push(id);
    }
    data.stores = [
        "Inside   LIST",
        "Master List",
        "backroom list",
        "History",
        "'North/West'",
        "North:West",
        "[]?*\\",
        "😀".repeat(24).as_str(),
        "=2+1",
        snapshot::TAB,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, name)| Store::new(i as i64 + 1, name))
    .collect();
    let bytes = workbook::build(&data, &PrintOptions::default()).unwrap();
    let mut book = Xlsx::new(Cursor::new(&bytes)).unwrap();
    let names = book.sheet_names();
    assert_eq!(names.len(), data.stores.len() + data.lists.len() + 1);
    let mut used = std::collections::HashSet::new();
    for name in &names {
        assert_ne!(import::normalized(name), "history");
        assert!(used.insert(import::normalized(name)));
        assert!(name.encode_utf16().count() <= 31);
        assert!(book.worksheet_formula(name).unwrap().is_empty());
    }
    let inside = book.worksheet_range("Inside List").unwrap();
    assert_eq!(inside[(1, 0)], "=1+2");
    for (i, store) in data.stores.iter().enumerate() {
        assert_eq!(inside[(0, i + 1)], store.name.as_str());
    }
    let restored = reimport(&bytes, "collisions").unwrap();
    assert_eq!(restored.stores, data.stores);
    assert_eq!(restored.lists, data.lists);
}

fn large_catalogue() -> Workspace {
    let mut data = Workspace::default();
    for id in 1..=6 {
        let name = if id == 1 {
            "Product".into()
        } else {
            format!("Store {id}")
        };
        data.stores.push(Store::new(id, name));
    }
    for id in 1..=137 {
        data.products.push(Product {
            id,
            name: format!("Item {id}"),
            lists: vec![if id <= 82 { 1 } else { 2 }],
        });
    }
    for (store, product, quantity, special) in [
        (1, 1, 7, false),
        (1, 42, 3, true),
        (6, 42, 4, false),
        (6, 82, 9, true),
        (6, 137, 11, true),
    ] {
        data.set_order(store, product, Order { quantity, special });
    }
    data
}

fn layout_overrides() -> PrintOptions {
    let mut options = PrintOptions::default();
    options.layouts.get_mut(3).fit = false;
    options.layouts.get_mut(1).columns = ProductColumns::One;
    options.layouts.get_mut(2).columns = ProductColumns::Two;
    options.layouts.get_mut(2).fit = false;
    options
}

#[test]
fn automatic_reports_read_down_then_across_with_one_set_of_totals() {
    let bytes = workbook::build(&large_catalogue(), &PrintOptions::default()).unwrap();
    let mut book = Xlsx::new(Cursor::new(bytes)).unwrap();
    let master = book.worksheet_range("Master List").unwrap();
    assert_eq!(master.get_size(), (43, 9));
    assert_eq!(master[(41, 0)], "Item 41");
    assert_eq!(master[(1, 5)], "Item 42");
    assert_eq!(master[(1, 6)], 4.0);
    assert_eq!(master[(1, 7)], 3.0);
    assert_eq!(master[(1, 8)], 7.0);
    assert_eq!(master[(42, 1)], 11.0);
    assert_eq!(master[(42, 2)], 12.0);
    assert_eq!(master[(42, 3)], 23.0);

    let inside = book.worksheet_range("Inside List").unwrap();
    assert_eq!(inside.get_size(), (43, 15));
    assert_eq!(inside[(0, 7)], Data::Empty);
    assert_eq!(inside[(0, 8)], "Product");
    assert_eq!(inside[(0, 14)], "Store 6");
    assert_eq!(inside[(1, 9)], 3.0);
    assert_eq!(inside[(41, 8)], "Item 82");
    assert_eq!(inside[(41, 14)], 9.0);
    assert_eq!(inside[(42, 1)], 10.0);
    assert_eq!(inside[(42, 6)], 13.0);

    let back = book.worksheet_range("Backroom List").unwrap();
    assert_eq!(back.get_size(), (57, 8));
    assert_eq!(back[(55, 0)], "Item 137");
    assert_eq!(back[(55, 6)], 11.0);
    let store = book.worksheet_range("Store 6").unwrap();
    assert_eq!(store.get_size(), (139, 4));
    assert_eq!(store[(137, 2)], 11.0);
}

#[test]
fn hiding_bottom_totals_only_changes_the_selected_report_tabs() {
    let data = large_catalogue();
    let mut options = PrintOptions::default();
    options.layouts.get_mut(3).hide_page_totals = true;
    options.layouts.get_mut(2).hide_page_totals = true;
    let bytes = workbook::build(&data, &options).unwrap();
    let mut book = Xlsx::new(Cursor::new(&bytes)).unwrap();

    let master = book.worksheet_range("Master List").unwrap();
    assert_eq!(master.height(), 42);
    assert_eq!(master[(41, 5)], "Item 82");
    assert_eq!(master[(41, 8)], 9.0);
    let back = book.worksheet_range("Backroom List").unwrap();
    assert_eq!(back.height(), 56);
    assert_eq!(back[(55, 6)], 11.0);

    let inside = book.worksheet_range("Inside List").unwrap();
    assert_eq!(inside[(42, 6)], 13.0);
    let store = book.worksheet_range("Store 6").unwrap();
    assert_eq!(store[(138, 3)], 24.0);
    let restored = reimport(&bytes, "hidden-totals").unwrap();
    assert_eq!(restored.products, data.products);
    assert_eq!(restored.lists, data.lists);
}

#[test]
fn fit_and_column_overrides_apply_to_each_report_independently() {
    let bytes = workbook::build(&large_catalogue(), &layout_overrides()).unwrap();
    let mut book = Xlsx::new(Cursor::new(bytes)).unwrap();
    assert_eq!(
        book.worksheet_range("Master List").unwrap().get_size(),
        (84, 4)
    );
    assert_eq!(
        book.worksheet_range("Inside List").unwrap().get_size(),
        (84, 7)
    );
    let back = book.worksheet_range("Backroom List").unwrap();
    assert_eq!(back.get_size(), (30, 17));
    assert_eq!(back[(0, 7)], "Short");
    assert_eq!(back[(0, 16)], "Short");
    assert_eq!(back[(28, 0)], "Item 110");
    assert_eq!(back[(1, 9)], "Item 111");
    assert_eq!(back[(27, 9)], "Item 137");
    assert_eq!(back[(27, 15)], 11.0);
    assert_eq!(back[(27, 16)], Data::Empty);
    assert_eq!(back[(28, 9)], Data::Empty);
    assert_eq!(back[(29, 6)], 11.0);
}

#[test]
fn wide_reports_keep_every_store_against_one_repeatable_product_column() {
    let mut data = large_catalogue();
    data.stores.push(Store::new(7, "Store 7"));
    data.set_order(
        7,
        82,
        Order {
            quantity: 5,
            special: false,
        },
    );
    let mut options = PrintOptions::default();
    options.layouts.get_mut(1).columns = ProductColumns::Two;
    let bytes = workbook::build(&data, &options).unwrap();
    let mut book = Xlsx::new(Cursor::new(bytes)).unwrap();
    let inside = book.worksheet_range("Inside List").unwrap();
    assert_eq!(inside.get_size(), (84, 8));
    assert_eq!(inside[(82, 0)], "Item 82");
    assert_eq!(inside[(82, 6)], 9.0);
    assert_eq!(inside[(82, 7)], 5.0);
    assert_eq!(inside[(83, 7)], 5.0);
}

fn workbook_path(tag: &str) -> PathBuf {
    // Cargo may build elsewhere when CARGO_TARGET_DIR is set.
    fs::create_dir_all("target").unwrap();
    Path::new("target").join(format!("{tag}-{}.xlsx", std::process::id()))
}

fn reimport(bytes: &[u8], tag: &str) -> Result<Workspace, String> {
    let path = workbook_path(tag);
    assert!(!path.exists());
    save(&path, bytes, Format::Excel).unwrap();
    let parsed = import::read(&path);
    fs::remove_file(&path).unwrap();
    let Parsed::Template(catalogue) = parsed? else {
        panic!("expected a template")
    };
    Ok(catalogue)
}

#[test]
fn workbook_reimports_the_catalogue_without_orders() {
    for (data, options) in [
        (sample::workspace(), PrintOptions::default()),
        (large_catalogue(), PrintOptions::default()),
        (large_catalogue(), layout_overrides()),
    ] {
        let catalogue = reimport(&workbook::build(&data, &options).unwrap(), "catalogue").unwrap();
        assert_eq!(catalogue.stores, data.stores);
        assert_eq!(catalogue.lists, data.lists);
        assert_eq!(catalogue.products, data.products);
        assert!(catalogue.orders.is_empty());
        assert!(!catalogue.sample);
        assert!(catalogue.delivery.is_empty());
    }
}

#[test]
fn custom_lists_share_products_once_and_restore_exact_sources_columns_and_empty_lists() {
    let mut data = Workspace {
        stores: vec![Store::new(12, "Dispatch List"), Store::new(8, "South")],
        lists: vec![
            List::packing(19, "Dispatch List", true),
            List::packing(7, "Morning", false),
            List {
                id: 28,
                name: "Combined".into(),
                kind: ListKind::Totals {
                    sources: vec![7, 19],
                    columns: vec![TotalColumn::Special, TotalColumn::Total],
                },
            },
            List {
                id: 42,
                name: "Morning only".into(),
                kind: ListKind::Totals {
                    sources: vec![7],
                    columns: vec![TotalColumn::Regular],
                },
            },
            List::packing(5, "Unused", false),
            List::totals(6, "Future", vec![5]),
        ],
        products: vec![
            Product {
                id: 37,
                name: "Product".into(),
                lists: vec![7, 19],
            },
            Product {
                id: 99,
                name: "Tea".into(),
                lists: vec![7],
            },
            Product {
                id: 14,
                name: "Coffee".into(),
                lists: vec![19],
            },
        ],
        ..Workspace::default()
    };
    for (store, product, quantity, special) in [
        (12, 37, 5, false),
        (8, 37, 2, true),
        (12, 99, 3, false),
        (8, 14, 4, true),
    ] {
        data.set_order(store, product, Order { quantity, special });
    }
    let mut options = PrintOptions::default();
    options.layouts.get_mut(28).columns = ProductColumns::Two;
    let bytes = workbook::build(&data, &options).unwrap();
    let mut book = Xlsx::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(
        book.sheet_names(),
        [
            "Dispatch List",
            "Morning List",
            "Combined List",
            "Morning only List",
            "Dispatch List (2)",
            "South",
            snapshot::TAB
        ]
    );
    let dispatch = book.worksheet_range("Dispatch List").unwrap();
    assert_eq!(dispatch[(0, 3)], "Short");
    assert_eq!(dispatch[(1, 2)], 2.0);
    assert_eq!(dispatch[(2, 0)], "Coffee");
    assert_eq!(book.worksheet_range("Morning List").unwrap().width(), 3);
    let combined = book.worksheet_range("Combined List").unwrap();
    assert_eq!(combined.get_size(), (4, 7));
    assert_eq!(combined[(0, 1)], "On Special");
    assert_eq!(combined[(0, 2)], "Total");
    assert_eq!(combined[(1, 1)], 2.0);
    assert_eq!(combined[(1, 2)], 7.0);
    assert_eq!(combined[(1, 4)], "Coffee");
    assert_eq!(combined[(3, 1)], 6.0);
    assert_eq!(combined[(3, 2)], 14.0);
    let morning = book.worksheet_range("Morning only List").unwrap();
    assert_eq!(morning.get_size(), (4, 2));
    assert_eq!(morning[(0, 1)], "Quantity");
    assert_eq!(morning[(3, 1)], 8.0);
    let store = book.worksheet_range("Dispatch List (2)").unwrap();
    assert_eq!(store.get_size(), (5, 4));
    assert_eq!(store[(4, 3)], 8.0);
    let restored = reimport(&bytes, "custom").unwrap();
    data.orders.clear();
    assert_eq!(restored, data);
}

#[test]
fn damaged_snapshot_cannot_override_the_visible_catalogue() {
    use snapshot::Entry;
    for (membership, visible_name) in [(77, "Bread"), (1, "Changed")] {
        let mut book = rust_xlsxwriter::Workbook::new();
        for tab in ["West", "Morning List"] {
            let sheet = book.add_worksheet().set_name(tab).unwrap();
            sheet.write_string(0, 0, "Product").unwrap();
            sheet.write_string(1, 0, visible_name).unwrap();
        }
        let entries = [
            Entry::Report {
                tab: Some("Morning List".into()),
                list: List::packing(1, "Morning", false),
            },
            Entry::Store {
                tab: "West".into(),
                store: Store::new(1, "West"),
            },
            Entry::Product(Product {
                id: 1,
                name: "Bread".into(),
                lists: vec![membership],
            }),
        ];
        snapshot::write(&mut book, entries.into_iter()).unwrap();
        assert!(reimport(&book.save_to_buffer().unwrap(), "damaged").is_err());
    }
}

#[test]
fn failed_replacement_preserves_existing_content_and_cleans_up() {
    let path = workbook_path("locked");
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    file.write_all(b"Original").unwrap();
    assert!(save(&path, b"New", Format::Excel).is_err());
    drop(file);
    assert_eq!(fs::read(&path).unwrap(), b"Original");
    save(&path, b"New", Format::Excel).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"New");
    fs::remove_file(path).unwrap();
    assert!(
        save(
            Path::new("target/test.db"),
            b"Wrong extension",
            Format::Excel
        )
        .is_err()
    );
}

#[test]
fn pdf_replacement_requires_the_right_extension_and_a_writable_destination() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Général.PDF");
    let bytes = b"%PDF-1.7\nexample\n%%EOF";
    fs::write(&path, b"old").unwrap();
    let lock = File::options()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(save(&path, bytes, Format::Pdf).is_err());
    drop(lock);
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    for other in [
        "orders.xlsx",
        "workspace.db",
        "orders.xlsx:extra.pdf",
        "orders",
    ] {
        assert!(save(&dir.path().join(other), bytes, Format::Pdf).is_err());
    }
    save(&path, bytes, Format::Pdf).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
#[ignore = "write a fictional workbook to target for manual inspection"]
fn sample_workbook() {
    let path = workbook_path("store-list-sample");
    assert!(!path.exists());
    let bytes =
        workbook::build(&sample::highlighted_workspace(), &PrintOptions::default()).unwrap();
    save(&path, &bytes, Format::Excel).unwrap();
    println!("Generated {}", path.display());
}
