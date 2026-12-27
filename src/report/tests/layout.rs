use super::*;

fn catalogue(inside: i64, back: i64) -> Workspace {
    let mut data = Workspace::default();
    for id in 1..=6 {
        data.stores.push(Store {
            id,
            name: format!("Market {id}"),
        });
    }
    for id in 1..=inside + back {
        data.products.push(Product {
            id,
            name: format!("Product {id}"),
            lists: vec![if id <= inside { 1 } else { 2 }],
        });
    }
    data
}

fn check_bounds(page: &Page) {
    for command in &page.commands {
        let (Command::Text { rect, .. } | Command::Fill { rect, .. }) = command;
        assert!(
            rect.x >= 100 && rect.y >= 100 && rect.w > 0 && rect.h > 0,
            "{rect:?}"
        );
        assert!(
            rect.x + rect.w <= 2000 && rect.y + rect.h <= 2870,
            "{rect:?}"
        );
    }
}

fn position(page: &Page, label: &str) -> Rect {
    page.commands
        .iter()
        .find_map(|command| match command {
            Command::Text { rect, text, .. } if text == label => Some(*rect),
            _ => None,
        })
        .unwrap()
}

#[test]
fn full_lists_fit_one_sheet_each_and_keep_catalogue_order() {
    let mut data = catalogue(82, 55);
    for (store, id, quantity, special) in [(1, 1, 3, false), (6, 42, 7, true), (6, 82, 9, false)] {
        data.set_order(store, id, Order { quantity, special });
    }
    for list in &data.lists {
        let report = list.report(&data, &PrintOptions::default());
        assert_eq!(report.pages.len(), 1);
        let page = &report.pages[0];
        check_bounds(page);
        let text = labels(page);
        let back = list.id == 2;
        let expected = if back { 83..=137 } else { 1..=82 };
        let names = text
            .iter()
            .filter(|s| s.starts_with("Product "))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            expected
                .map(|id| format!("Product {id}"))
                .collect::<Vec<_>>()
        );
        assert!(text.contains(&"Page 1 of 1"));
        assert_eq!(text.iter().filter(|&&s| s == "Page total").count(), 1);
        if back {
            assert_eq!(report.pagination.columns, 1);
            assert!(text.contains(&"Short"));
            assert_eq!(
                position(page, "Product 83").x,
                position(page, "Product 137").x
            );
        } else {
            assert_eq!(report.pagination.columns, 2);
            let first = position(page, "Product 1");
            let right = position(page, "Product 42");
            assert!(first.x + first.w < right.x);
            assert_eq!(first.y, right.y);
            assert_eq!(
                position(page, "Product 41").y,
                position(page, "Product 82").y
            );
            if list.is_totals() {
                assert_eq!(text.iter().filter(|&&s| s == "Product").count(), 2);
                assert!(
                    text.windows(4)
                        .any(|w| w == ["Page total", "12", "7", "19"])
                );
                assert!(text.windows(3).any(|w| w == ["Product 42", "7", "7"]));
            } else {
                assert!(text.windows(2).any(|w| w == ["Product 42", "7 S"]));
                assert!(
                    text.windows(7)
                        .any(|w| w == ["Page total", "3", "0", "0", "0", "0", "16"])
                );
                // All six stores have the same prefix, so their codes must differ.
                assert!(text.contains(&"S6 · Market 6"));
                assert_eq!(text.iter().filter(|&&s| s == "S1").count(), 4);
            }
        }
    }
    assert_eq!(
        data.lists
            .iter()
            .map(|list| list.pages(&data, &roomy()).len())
            .collect::<Vec<_>>(),
        [3, 3, 2]
    );
}

#[test]
fn hiding_page_totals_gives_products_more_space_without_losing_store_codes_or_quantities() {
    let mut data = catalogue(82, 55);
    data.set_order(
        6,
        42,
        Order {
            quantity: 7,
            special: true,
        },
    );
    let mut options = PrintOptions::default();
    for (id, first) in [(1, "Product 1"), (2, "Product 83"), (3, "Product 1")] {
        let list = data.list(id).unwrap();
        let original = list.pages(&data, &options);
        assert!(labels(&original[0]).contains(&"Page total"));
        options.layouts.get_mut(id).hide_page_totals = true;
        let pages = list.pages(&data, &options);
        let [page] = pages.as_slice() else {
            panic!("Expected one page for {}", list.name);
        };
        check_bounds(page);
        assert!(position(page, first).h > position(&original[0], first).h);
        let text = labels(page);
        assert!(!text.contains(&"Page total"));
        assert!(text.contains(&"Page 1 of 1"));
        if list.is_totals() {
            assert!(text.windows(3).any(|w| w == ["Product 42", "7", "7"]));
            assert_eq!(text.iter().filter(|&&s| s == "Total").count(), 2);
        } else if list.shortage() {
            assert!(text.contains(&"Short"));
        } else {
            assert!(text.contains(&"S6 · Market 6"));
            assert!(text.windows(2).any(|w| w == ["Product 42", "7 S"]));
        }
    }

    // When the column headings already identify each store, omit the key too.
    let inside = data.list(1).unwrap().pages(&data, &options);
    for store in &mut data.stores {
        store.name = format!("M{}", store.id);
    }
    let short = data.list(1).unwrap().pages(&data, &options);
    assert!(labels(&short[0]).contains(&"M6"));
    assert!(position(&short[0], "Product 1").h > position(&inside[0], "Product 1").h);
}

#[test]
fn hidden_totals_fit_more_rows_per_column_and_still_paginate_at_the_limit() {
    for (fit, columns, capacity) in [
        (false, ProductColumns::One, 35),
        (false, ProductColumns::Two, 70),
        (true, ProductColumns::One, 92),
        (true, ProductColumns::Two, 184),
    ] {
        let mut data = catalogue(capacity + 1, 0);
        let list = data.list(1).unwrap();
        let mut options = PrintOptions::default();
        *options.layouts.get_mut(1) = Layout {
            fit,
            columns,
            hide_page_totals: true,
        };
        let pages = list.pages(&data, &options);
        assert_eq!(pages.len(), 2);
        assert!(pages.iter().all(|p| !labels(p).contains(&"Page total")));
        assert!(labels(&pages[1]).contains(&format!("Product {}", capacity + 1).as_str()));

        data.products.pop();
        let list = data.list(1).unwrap();
        let pages = list.pages(&data, &options);
        assert_eq!(pages.len(), 1);
        check_bounds(&pages[0]);
        assert!(labels(&pages[0]).contains(&format!("Product {capacity}").as_str()));
        options.layouts.get_mut(1).hide_page_totals = false;
        assert_eq!(list.pages(&data, &options).len(), 2);
    }
}

#[test]
fn column_and_fit_controls_are_independent_and_follow_filtering() {
    let mut data = catalogue(83, 55);
    let mut options = PrintOptions::default();
    options.layouts.get_mut(1).columns = ProductColumns::One;
    *options.layouts.get_mut(2) = Layout {
        columns: ProductColumns::Two,
        fit: false,
        ..Layout::default()
    };
    let master = data.list(3).unwrap().pages(&data, &options);
    assert_eq!(
        position(&master[0], "Product 1").y,
        position(&master[0], "Product 43").y
    );
    assert!(position(&master[0], "Product 42").y > position(&master[0], "Product 83").y);
    let inside = data.list(1).unwrap().pages(&data, &options);
    assert_eq!(inside.len(), 1);
    assert_eq!(
        position(&inside[0], "Product 1").x,
        position(&inside[0], "Product 83").x
    );
    let back = data.list(2).unwrap().pages(&data, &options);
    assert_eq!(back.len(), 1);
    assert_eq!(
        labels(&back[0]).iter().filter(|&&s| s == "Short").count(),
        2
    );
    options.layouts.get_mut(3).fit = false;
    assert_eq!(data.list(3).unwrap().pages(&data, &options).len(), 3);
    options.layouts.get_mut(3).columns = ProductColumns::Two;
    let master = data.list(3).unwrap().pages(&data, &options);
    assert_eq!(master.len(), 2);
    assert!(labels(&master[0]).contains(&"Product 68"));
    assert!(labels(&master[1]).contains(&"Product 69"));

    data.set_order(
        4,
        83,
        Order {
            quantity: 9999,
            special: true,
        },
    );
    let filtered = PrintOptions {
        hide_unordered_products: true,
        hide_inactive_stores: true,
        ..Default::default()
    };
    let report = data.list(1).unwrap().report(&data, &filtered);
    assert_eq!(report.pagination.columns, 1);
    assert!(
        labels(&report.pages[0])
            .windows(3)
            .any(|w| w == ["Market 4", "Product 83", "9999 S"])
    );
    assert!(data.list(2).unwrap().pages(&data, &filtered).is_empty());
}

#[test]
fn very_large_lists_continue_on_numbered_pages_without_omitting_quantities() {
    let mut data = catalogue(181, 0);
    for id in 7..=11 {
        data.stores.push(Store {
            id,
            name: format!("Market {id}"),
        });
    }
    for store in 1..=11 {
        for product in 1..=181 {
            data.set_order(
                store,
                product,
                Order {
                    quantity: product as u32,
                    special: true,
                },
            );
        }
    }
    for columns in [ProductColumns::One, ProductColumns::Two] {
        let mut options = PrintOptions::default();
        options.layouts.get_mut(1).columns = columns;
        let pages = data.list(1).unwrap().pages(&data, &options);
        let expected = if columns == ProductColumns::One { 6 } else { 4 };
        assert_eq!(pages.len(), expected);
        let mut counts = [0; 182];
        for (i, page) in pages.iter().enumerate() {
            check_bounds(page);
            let lines = labels(page);
            assert!(lines.contains(&format!("Page {} of {expected}", i + 1).as_str()));
            for quantity in lines.iter().filter_map(|s| s.strip_suffix(" S")) {
                counts[quantity.parse::<usize>().unwrap()] += 1;
            }
        }
        assert!(counts[1..].iter().all(|n| *n == 11));
    }
}
