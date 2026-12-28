use crate::model::{Order, Product, Store, Workspace};

/// Fictional starter data, so the editor and all print layouts can be tried offline.
pub fn workspace() -> Workspace {
    let mut data = Workspace {
        sample: true,
        delivery: "Morning delivery".to_owned(),
        ..Workspace::default()
    };
    for (index, name) in ["Harbour", "Hilltop", "Market", "Parkside"]
        .iter()
        .enumerate()
    {
        data.stores.push(Store::new(index as i64 + 1, *name));
    }
    let inside = [
        ("Country sourdough", [12, 6, 8, 4]),
        ("Wholemeal loaf", [8, 4, 4, 5]),
        ("Seeded loaf", [6, 8, 4, 0]),
        ("White rolls · 6 pack", [10, 0, 7, 8]),
        ("White rolls · 12 pack", [0, 4, 3, 6]),
        ("Olive focaccia", [4, 3, 4, 6]),
        ("Rye loaf", [5, 5, 2, 1]),
        ("Baguette", [7, 9, 3, 6]),
        ("Ciabatta", [3, 5, 6, 2]),
        ("Brioche rolls · 4 pack", [9, 4, 7, 3]),
        ("Fruit loaf", [4, 2, 4, 1]),
        ("Plain bagels · 4 pack", [0, 3, 6, 8]),
        ("Sesame bagels · 4 pack", [8, 4, 7, 9]),
        ("English muffins", [3, 5, 2, 4]),
        ("Oat loaf", [7, 3, 3, 7]),
        ("Pita bread", [4, 2, 6, 2]),
    ];
    let backroom = [
        ("Bread bags · small", [8, 9, 4, 6]),
        ("Bread bags · large", [6, 0, 3, 4]),
        ("Paper carry bags", [12, 6, 5, 4]),
        ("Cake boxes", [4, 2, 3, 4]),
        ("Serviettes", [0, 2, 3, 2]),
        ("Coffee cups", [5, 4, 4, 7]),
    ];
    for (list_id, products) in [(1, inside.as_slice()), (2, backroom.as_slice())] {
        for (name, quantities) in products {
            let id = data.products.len() as i64 + 1;
            data.products.push(Product {
                id,
                name: name.to_string(),
                lists: vec![list_id],
            });
            for (index, &quantity) in quantities.iter().enumerate() {
                let store = data.stores[index].id;
                let special = matches!(
                    (store, id),
                    (1, 3 | 8 | 19) | (2, 5 | 14) | (3, 1 | 7) | (4, 10)
                );
                data.set_order(store, id, Order { quantity, special });
            }
        }
    }
    data
}

#[cfg(test)]
pub fn highlighted_workspace() -> Workspace {
    let mut data = workspace();
    for list in &mut data.lists {
        if let crate::model::ListKind::Packing { marker_style, .. } = &mut list.kind {
            marker_style.highlight = true;
        }
    }
    data
}
