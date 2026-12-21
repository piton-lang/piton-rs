use crate::events;
use crate::order::{parse_line, Order, Status};
use crate::policy;
use crate::receipts::Printer;
use crate::store::Store;

pub fn run(args: &[String]) -> Result<String, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (dir, rest) = words.split_first().ok_or("usage: takeaway DIR COMMAND")?;
    let store = Store::open(dir)?;
    match rest {
        ["place", id, customer, lines @ ..] => place(&store, id, customer, lines),
        ["accept", id, "--at", at] => accept(&store, id, seconds(at)?),
        ["cancel", id, "--at", at] => cancel(&store, id, seconds(at)?),
        ["refund", id] => refund(&store, id),
        ["show", id] => show(&store, id),
        ["receipts"] => Ok(Printer::new().summary()),
        _ => Err("unknown command".into()),
    }
}

fn seconds(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| format!("bad time `{text}`"))
}

fn place(store: &Store, id: &str, customer: &str, lines: &[&str]) -> Result<String, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("id must be letters and digits".into());
    }
    if customer.contains('|') {
        return Err("customer must not contain `|`".into());
    }
    if lines.is_empty() {
        return Err("an order needs a dish".into());
    }
    if store.exists(id) {
        return Err(format!("order {id} exists"));
    }
    let lines = lines.iter().map(|l| parse_line(l)).collect::<Result<Vec<_>, _>>()?;
    let order = Order { id: id.into(), customer: customer.into(), status: Status::Placed, accepted_at: 0, lines };
    store.save(&order)?;
    events::publish(store, "placed", id, &order.total().to_string())?;
    Ok(format!("placed {id} {}", order.total()))
}

fn accept(store: &Store, id: &str, at: u64) -> Result<String, String> {
    let mut order = store.load(id)?;
    if order.status != Status::Placed {
        return Err(format!("order {id} cannot be accepted"));
    }
    order.status = Status::Accepted;
    order.accepted_at = at;
    store.save(&order)?;
    events::publish(store, "accepted", id, &at.to_string())?;
    Ok(format!("accepted {id}"))
}

fn cancel(store: &Store, id: &str, now: u64) -> Result<String, String> {
    let mut order = store.load(id)?;
    if !policy::may_cancel(&order, now) {
        return Err(format!("order {id} is too late to cancel"));
    }
    order.status = Status::Cancelled;
    store.save(&order)?;
    events::publish(store, "cancelled", id, &order.customer)?;
    Ok(format!("cancelled {id}"))
}

fn refund(store: &Store, id: &str) -> Result<String, String> {
    let mut order = store.load(id)?;
    if order.status != Status::Cancelled {
        return Err(format!("order {id} is not cancelled"));
    }
    let cents = policy::refund_amount(&order);
    order.status = Status::Refunded;
    store.save(&order)?;
    events::publish(store, "refunded", id, &cents.to_string())?;
    Ok(format!("refunded {id} {cents}"))
}

fn show(store: &Store, id: &str) -> Result<String, String> {
    let order = store.load(id)?;
    Ok(format!("{} {} {} {}", order.id, order.status.code(), order.customer, order.total()))
}
