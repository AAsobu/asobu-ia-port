//! The sales of a shop, invented, as a panel in the chat: figures, a chart to touch and a table to sort. There
//! is no HTML here: the panel is made of parts. For one that changes things, see `cards`, and for a page of your
//! own, `editor`.
//!
//! Build it with `cargo build --example sales`, and put it in the chat's program as `examples/panel/main.rs` says.
//! Then ask for the sales. It keeps `sales.json` and `sales.ia-port` in the folder where it is started.

use asobu_ia_port::{
    Arg, Fail, Panel, Part, Port, Saved, read,
    serde_json::{Value, json},
};
use serde::{Deserialize, Serialize};
use std::process::ExitCode;

#[derive(Clone, Serialize, Deserialize)]
struct Shop {
    /// Of each day, the last one today.
    orders: Vec<u32>,
    /// Name, part of the orders in a hundred, and how full the store is.
    products: Vec<(String, u32, u32)>,
}
type App = Saved<Shop>;

fn invented() -> Shop {
    let products = [
        ("T-shirt", 42, 70),
        ("Mug", 28, 22),
        ("Notebook", 19, 90),
        ("Bag", 11, 45),
    ];
    Shop {
        orders: vec![
            22, 31, 38, 29, 18, 14, 23, 35, 41, 36, 24, 17, 25, 38, 46, 39, 27, 21, 30, 42, 49, 43,
            31, 18, 24, 21, 35, 42, 58, 47,
        ],
        products: products.map(|(n, o, s)| (n.into(), o, s)).into(),
    }
}

fn sales(shop: &Shop, period: &str) -> Value {
    let long = if period == "30 days" { 30 } else { 7 };
    let days = &shop.orders[shop.orders.len().saturating_sub(long)..];
    let days: Vec<_> = days
        .iter()
        .zip(1..)
        .map(|(n, d)| json!({"day": format!("Day {d}"), "orders": n}))
        .collect();
    let orders: u32 = shop.orders.iter().rev().take(long).sum();
    let best = days
        .iter()
        .max_by_key(|d| d["orders"].as_u64())
        .map(|d| &d["day"]);
    let products: Vec<_> = shop.products.iter().map(|(name, part, stock)| json!({"name": name, "orders": orders * part / 100, "stock": stock})).collect();
    json!({"period": period, "orders": orders, "income": format!("{} €", orders * 19), "best": best, "days": days, "products": products})
}

fn port() -> Result<Port<App>, Fail> {
    Port::new("sales-example", env!("CARGO_PKG_VERSION"), "sales.ia-port")
        .guide("The sales of a shop. All of it is invented.")
        .action(
            read(
                "sales",
                "Orders of each day, and of each product. Some programs also show them as a panel.",
            )
            .arg(Arg::choice("period", &["7 days", "30 days"]).help("Without it, 7 days."))
            .run(|shop: &App, call| {
                Ok(sales(
                    shop,
                    call.get("period")
                        .and_then(Value::as_str)
                        .unwrap_or("7 days"),
                ))
            }),
        )
        .panel(Panel::parts(
            "sales",
            [
                Part::heading("Shop sales"),
                Part::choice("sales", "period").label("Period"),
                Part::row([
                    Part::figure("{orders}", "Orders"),
                    Part::figure("{income}", "Income"),
                    Part::figure("{best}", "Best day"),
                ]),
                Part::chart("days", "day", "orders").label("Orders each day"),
                Part::table("products")
                    .column("Product", Part::text("{name}"))
                    .column("Orders", Part::text("{orders}"))
                    .column(
                        "Stock",
                        Part::bar("stock").label("{stock} %").low(30, "Low"),
                    ),
            ],
        ))
        .build()
}

fn main() -> Result<ExitCode, Fail> {
    let mut app = Saved::open("sales.json", invented())?;
    let port = port()?;
    if let Some(code) = port.run_from_args(&mut app) {
        return Ok(code);
    }
    port.desk()?.console().run(&mut app)?;
    Ok(ExitCode::SUCCESS)
}
