use super::*;

fn grid<const WIDTH: usize>(rows: &[[&str; WIDTH]]) -> Range<Data> {
    let mut grid = Range::new((0, 0), (rows.len() as u32 - 1, WIDTH as u32 - 1));
    for (r, row) in rows.iter().enumerate() {
        for (c, &text) in row.iter().enumerate() {
            if !text.is_empty() {
                grid[(r, c)] = text.into();
            }
        }
    }
    grid
}

fn workbook<const N: usize>(sheets: [(&str, Range<Data>); N]) -> Result<Parsed, String> {
    parse(
        sheets
            .into_iter()
            .map(|(name, data)| Ok((name.to_owned(), data))),
    )
}

fn store() -> Range<Data> {
    grid(&[
        ["Product", "Quantity", "ON Special"],
        ["Paper bags", "5", "YES"],
        ["Oat rolls", "3", ""],
        ["Rye loaf", "", ""],
    ])
}

#[test]
fn template_uses_sheet_order_and_matches_groups_by_name_without_old_orders() {
    let mut second_store = store();
    second_store[(1, 0)] = "Rye loaf".into();
    second_store[(3, 0)] = "Paper bags".into();
    let parsed = workbook([
        ("West", store()),
        ("East", second_store),
        ("Backroom List", grid(&[["Product"], [""], ["Paper bags"]])),
        (
            "Inside List",
            grid(&[["Product"], ["Rye loaf"], ["Product"], ["OAT  Rolls"]]),
        ),
    ])
    .unwrap();
    let Parsed::Template(workspace) = parsed else {
        panic!("expected catalogue")
    };
    assert_eq!(workspace.stores[0].name, "West");
    assert_eq!(workspace.stores[1].name, "East");
    assert_eq!(workspace.lists, legacy_lists());
    assert_eq!(
        workspace
            .products
            .iter()
            .map(|p| (p.name.as_str(), p.lists.as_slice()))
            .collect::<Vec<_>>(),
        [
            ("Paper bags", &[2][..]),
            ("Oat rolls", &[1][..]),
            ("Rye loaf", &[1][..]),
        ]
    );
    assert!(workspace.orders.is_empty());
    assert!(!workspace.sample);
    workspace.validate().unwrap();
}

#[test]
fn custom_packing_tabs_can_overlap_and_a_summary_is_not_a_list() {
    let Parsed::Template(data) = workbook([
        ("West", store()),
        ("Summary", grid(&[["Product"], ["Other product"]])),
        (
            "Fresh List",
            grid(&[["Product"], ["Oat rolls"], ["Rye loaf"]]),
        ),
        (
            "PM run LIST",
            grid(&[
                ["Product", "West", "Short"],
                ["RYE   LOAF", "53", "4"],
                ["Paper bags", "12", ""],
            ]),
        ),
        ("Spare List", grid(&[["Product"]])),
    ])
    .unwrap() else {
        panic!("expected catalogue")
    };
    data.validate().unwrap();
    let lists: Vec<_> = data.packing_lists().collect();
    assert_eq!(
        lists.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Fresh", "PM run", "Spare"]
    );
    assert!(!lists[0].shortage());
    assert!(lists[1].shortage());
    assert_eq!(data.products.len(), 3);
    assert_eq!(data.products[2].lists, [lists[0].id, lists[1].id]);
    assert_eq!(data.products[0].lists, [lists[1].id]);
    assert_eq!(
        data.lists[0],
        List::totals(
            data.lists[0].id,
            "Master",
            lists.iter().map(|l| l.id).collect()
        )
    );
    assert!(data.orders.is_empty());
}

#[test]
fn missing_or_ambiguous_products_stop_the_import() {
    let inside = grid(&[["Product"], ["Rye loaf"], ["Oat rolls"]]);
    let backroom = grid(&[["Product"], ["Paper bags"]]);
    assert!(workbook([("West", store()), ("Inside List", inside.clone())]).is_err());
    let mut duplicate = store();
    duplicate[(3, 0)] = " Oat  rolls ".into();
    for second in [
        duplicate,
        grid(&[["Product", "Quantity", "On Special"], ["Rye loaf", "", ""]]),
    ] {
        assert!(
            workbook([
                ("West", store()),
                ("East", second),
                ("Inside List", inside.clone()),
                ("Backroom List", backroom.clone()),
            ])
            .is_err()
        );
    }
    assert!(
        workbook([
            ("West", store()),
            ("Inside List", inside),
            (
                "Backroom List",
                grid(&[["Product"], ["Paper bags"], ["Unknown product"]])
            ),
        ])
        .is_err()
    );
}

#[test]
fn two_copies_on_the_same_custom_packing_sheet_are_rejected() {
    let result = workbook([
        ("West", store()),
        (
            "Delivery List",
            grid(&[
                ["Product"],
                ["Paper bags"],
                ["Oat rolls"],
                ["Rye loaf"],
                [" OAT  Rolls "],
            ]),
        ),
    ]);
    assert!(result.unwrap_err().contains("only once"));
}

#[test]
fn split_templates_validate_the_right_product_column_even_for_a_store_named_product() {
    let mut inside = grid(&[
        ["Product", "Product", "", "Product", "Product"],
        ["Rye loaf", "7", "", "Oat rolls", "4"],
    ]);
    let parse = |inside| {
        workbook([
            ("Product", store()),
            ("Inside List", inside),
            ("Backroom List", grid(&[["Product"], ["Paper bags"]])),
        ])
    };
    assert!(parse(inside.clone()).is_ok());
    inside[(1, 3)] = " RYE  loaf ".into();
    assert!(parse(inside.clone()).unwrap_err().contains("only once"));
    inside[(1, 3)] = Data::Int(12);
    assert!(parse(inside).unwrap_err().contains("must be text"));
}

fn form() -> Range<Data> {
    let mut form = grid(&[
        [
            "Morning", "", "", "", "", "", "", "", "", "", "", "", "", "",
        ],
        [
            "", "Size", "Code", "Wght", "Special", "Need", "Order", "", "SIZE", "code", "Wght",
            "Special", "Need", "Order",
        ],
        [
            "Oat rolls",
            "pair",
            "007",
            "",
            " Yes ",
            "8",
            "",
            "Rye loaf",
            "",
            "",
            "",
            "",
            "47",
            "2",
        ],
        [
            "Buns", "", "", "", "", "6", "0", "Bags", "", "", "", "", "8", "",
        ],
    ]);
    form[(1, 7)] = Data::Int(2);
    form[(2, 6)] = Data::Float(4.0);
    form
}

#[test]
fn order_reads_all_blocks_and_ignores_need_zero_and_blank_cells() {
    let parsed = workbook([("Summary", grid(&[["Total"]])), ("Order List", form())]).unwrap();
    let Parsed::Order(order) = parsed else {
        panic!("expected an order")
    };
    assert_eq!(
        order.lines,
        [
            Line {
                name: "Oat rolls".into(),
                code: "007".into(),
                size: "pair".into(),
                quantity: 4,
                special: true,
                location: "G3".into(),
                ..Line::default()
            },
            Line {
                name: "Rye loaf".into(),
                quantity: 2,
                location: "N3".into(),
                ..Line::default()
            },
        ]
    );
    assert!(order.warnings.is_empty());
}

#[test]
fn each_block_uses_its_own_order_heading_even_when_need_comes_last() {
    let mut data = form();
    data[(1, 5)] = "Order".into();
    data[(1, 6)] = "Need".into();
    data[(3, 5)] = Data::Empty;
    let Parsed::Order(order) = workbook([("Form", data)]).unwrap() else {
        panic!("expected order");
    };
    assert_eq!(order.lines.len(), 2);
    assert_eq!(order.lines[0].quantity, 8);
    assert!(order.lines[0].special);
    assert_eq!(order.lines[1].quantity, 2);
}

#[test]
fn invalid_rows_are_located_and_never_silently_dropped() {
    for (column, value) in [
        (6, Data::Float(0.5)),
        (6, Data::Int(-1)),
        (6, Data::Int(10000)),
        (6, "two".into()),
        (4, "maybe".into()),
        (0, Data::Empty),
    ] {
        let mut data = form();
        data[(2, column)] = value;
        assert!(workbook([("Form", data)]).unwrap_err().contains("Row 3"));
    }
}

#[test]
fn partial_or_multiple_forms_cannot_be_imported_as_a_single_order() {
    let mut broken = form();
    broken[(1, 13)] = "Substitute".into();
    assert!(workbook([("Form", broken)]).is_err());
    assert!(workbook([("First", form()), ("Second", form())]).is_err());
    assert!(workbook([("West", store()), ("Form", form())]).is_err());
}
