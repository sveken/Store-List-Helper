use super::*;
use crate::model::Order;

fn labels(page: &Page) -> Vec<&str> {
    page.commands
        .iter()
        .filter_map(|command| match command {
            Command::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn roomy() -> PrintOptions {
    let mut options = PrintOptions::default();
    for list in [1, 2, 3] {
        options.layouts.get_mut(list).fit = false;
    }
    options
}

#[test]
fn master_separates_specials_and_excludes_backroom() {
    let mut data = crate::sample::workspace();
    data.orders.clear();
    data.set_order(
        1,
        1,
        Order {
            quantity: 4,
            special: false,
        },
    );
    data.set_order(
        3,
        1,
        Order {
            quantity: 9,
            special: true,
        },
    );
    data.set_order(
        2,
        17,
        Order {
            quantity: 1,
            special: true,
        },
    );
    let pages = data.list(3).unwrap().pages(&data, &PrintOptions::default());
    let master = labels(&pages[0]);
    assert!(
        master
            .windows(4)
            .any(|row| row == ["Country sourdough", "4", "9", "13"])
    );
    assert!(
        master
            .windows(4)
            .any(|row| row == ["Page total", "4", "9", "13"])
    );
    assert!(!master.contains(&"Bread bags · small"));
    let back = data.list(2).unwrap().pages(&data, &PrintOptions::default());
    assert!(labels(&back[0]).contains(&"1 SP"));
    assert!(labels(&back[0]).contains(&"Short"));
    assert!(!labels(&back[0]).contains(&"Country sourdough"));
}

#[test]
fn wide_and_long_catalogues_paginate_without_dropping_or_duplicating_orders() {
    let mut data = Workspace::default();
    for id in 1..=7 {
        data.stores.push(Store::new(id, format!("Store {id}")));
    }
    for id in 1..=75 {
        data.products.push(Product {
            id,
            name: format!("Item {id}"),
            lists: vec![1],
        });
        data.set_order(
            7,
            id,
            Order {
                quantity: 11,
                special: true,
            },
        );
    }
    data.stores.reverse();
    let pages = data.list(1).unwrap().pages(&data, &roomy());
    assert_eq!(pages.len(), 6);
    assert_eq!(
        pages
            .iter()
            .flat_map(labels)
            .filter(|&s| s == "11 SP")
            .count(),
        75
    );
    assert!(labels(&pages[0]).contains(&"Store 7"));
    assert!(!labels(&pages[3]).contains(&"Store 7"));
    assert!(labels(&pages[5]).contains(&"Page 6 of 6"));
    let master = data.list(3).unwrap().pages(&data, &roomy());
    assert_eq!(master.len(), 3);
    assert!(
        labels(&master[2])
            .windows(4)
            .any(|row| row == ["Page total", "0", "77", "77"])
    );
    for page in pages.iter().chain(master.iter()) {
        for command in &page.commands {
            let (Command::Text { rect, .. } | Command::Fill { rect, .. }) = command;
            assert!(rect.x >= 100 && rect.y >= 100 && rect.w > 0 && rect.h > 0);
            assert!(rect.x + rect.w <= 2000 && rect.y + rect.h <= 2870);
        }
    }
    let compact = data.list(1).unwrap().pages(
        &data,
        &PrintOptions {
            hide_inactive_stores: true,
            ..roomy()
        },
    );
    assert_eq!(compact.len(), 3);
    assert!(compact.iter().all(|page| labels(page).contains(&"Store 7")));
    assert!(labels(&compact[2]).contains(&"Page 3 of 3"));
}

#[test]
fn filters_keep_specials_and_check_stores_per_list() {
    let mut data = crate::sample::workspace();
    data.orders.clear();
    let mut options = PrintOptions {
        hide_unordered_products: true,
        hide_inactive_stores: false,
        ..Default::default()
    };
    assert!(data.list(3).unwrap().pages(&data, &options).is_empty());
    data.set_order(
        1,
        1,
        Order {
            quantity: 3,
            special: true,
        },
    );
    data.set_order(
        2,
        17,
        Order {
            quantity: 6,
            special: false,
        },
    );
    let unfiltered_stores = data.list(1).unwrap().pages(&data, &options);
    let page = labels(&unfiltered_stores[0]);
    assert!(page.contains(&"Hilltop"));
    assert!(!page.contains(&"Wholemeal loaf"));
    options.hide_inactive_stores = true;
    let inside = data.list(1).unwrap().pages(&data, &options);
    let back = data.list(2).unwrap().pages(&data, &options);
    let master = data.list(3).unwrap().pages(&data, &options);
    assert!(
        labels(&inside[0])
            .windows(3)
            .any(|row| row == ["Harbour", "Country sourdough", "3 SP"])
    );
    assert!(
        labels(&back[0])
            .windows(4)
            .any(|row| row == ["Hilltop", "Short", "Bread bags · small", "6"])
    );
    assert!(
        labels(&master[0])
            .windows(4)
            .any(|row| row == ["Page total", "0", "3", "3"])
    );
    data.orders.clear();
    options.hide_unordered_products = false;
    assert!(
        data.lists
            .iter()
            .all(|list| list.pages(&data, &options).is_empty())
    );
}

mod layout;

#[test]
fn overlapping_lists_share_orders_and_total_each_product_just_once() {
    use crate::model::TotalColumn::{Regular, Special, Total};
    let mut data = crate::sample::workspace();
    data.orders.clear();
    data.products[0].lists.push(2);
    data.lists[2].kind = ListKind::Packing {
        shortage: true,
        special_marker: "*".into(),
        marker_style: MarkerStyle {
            bold: true,
            italic: false,
            highlight: true,
        },
    };
    data.set_order(
        1,
        1,
        Order {
            quantity: 5,
            special: true,
        },
    );
    data.set_order(
        2,
        1,
        Order {
            quantity: 3,
            special: false,
        },
    );
    data.set_order(
        3,
        17,
        Order {
            quantity: 7,
            special: true,
        },
    );
    let options = PrintOptions {
        hide_unordered_products: true,
        ..Default::default()
    };
    for (id, marked, legend) in [
        (1, "5 SP", "By store   /   SP = on special"),
        (
            2,
            "5 *",
            "By store   /   * = on special   /   Mark shortages in the last column",
        ),
    ] {
        let list = data.list(id).unwrap();
        let pages = list.pages(&data, &options);
        let rows = labels(&pages[0]);
        assert!(rows.contains(&legend));
        let mut marked_parts = 0;
        for command in &pages[0].commands {
            if let Command::Text {
                text,
                style: TextStyle::Marker { range, style },
                ..
            } = command
            {
                assert_eq!(&text[range.clone()], if id == 1 { "SP" } else { "*" });
                assert_eq!(style.italic, id == 1);
                assert_eq!(style.bold, id == 2);
                marked_parts += 1;
            }
        }
        // The key and each on-special quantity, never the regular order or totals.
        assert_eq!(marked_parts, if id == 1 { 2 } else { 3 });
        assert!(
            rows.windows(3)
                .any(|row| row == ["Country sourdough", marked, "3"])
        );
        assert_eq!(rows.contains(&"Short"), list.shortage());
    }
    for (columns, sums) in [
        (vec![Special], vec!["12"]),
        (vec![Regular, Special], vec!["3", "12"]),
        (vec![Total], vec!["15"]),
        (vec![Special, Total], vec!["12", "15"]),
    ] {
        let list = List {
            id: 17,
            name: "Combined".into(),
            kind: ListKind::Totals {
                sources: vec![1, 2],
                columns,
            },
        };
        let pages = list.pages(&data, &options);
        let rows = labels(&pages[0]);
        assert!(rows.contains(&"Combined list"));
        assert_eq!(
            rows.iter().filter(|&&s| s == "Country sourdough").count(),
            1
        );
        assert!(!rows.contains(&"Short"));
        for col in [Regular, Special, Total] {
            assert_eq!(rows.contains(&col.label()), list.columns().contains(&col));
        }
        let start = rows.iter().position(|&s| s == "Page total").unwrap() + 1;
        assert_eq!(rows[start..start + sums.len()], sums);
    }
}
