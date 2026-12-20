use std::fs;
use std::path::PathBuf;

use crate::order::{parse_line, Order, Status};

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open(dir: &str) -> Result<Store, String> {
        let dir = PathBuf::from(dir);
        fs::create_dir_all(dir.join("orders")).map_err(|e| format!("cannot open store: {e}"))?;
        Ok(Store { dir })
    }

    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }

    /// One file for each order: a header with `|`, then one line per dish.
    pub fn save(&self, order: &Order) -> Result<(), String> {
        let mut text = format!("v1|{}|{}|{}|{}\n", order.id, order.customer, order.status.code(), order.accepted_at);
        for line in &order.lines {
            text.push_str(&format!("{}:{}:{}\n", line.dish, line.count, line.cents));
        }
        fs::write(self.dir.join("orders").join(format!("{}.order", order.id)), text).map_err(|e| format!("cannot save: {e}"))
    }

    pub fn load(&self, id: &str) -> Result<Order, String> {
        let text = fs::read_to_string(self.dir.join("orders").join(format!("{id}.order"))).map_err(|_| format!("no order {id}"))?;
        let mut rows = text.lines();
        let header: Vec<&str> = rows.next().unwrap_or("").split('|').collect();
        let ["v1", id, customer, status, accepted_at] = header[..] else {
            return Err(format!("order {id} is damaged"));
        };
        let status = Status::parse(status).ok_or_else(|| format!("order {id} is damaged"))?;
        let lines = rows.map(parse_line).collect::<Result<Vec<_>, _>>()?;
        Ok(Order { id: id.into(), customer: customer.into(), status, accepted_at: accepted_at.parse().unwrap_or(0), lines })
    }

    pub fn exists(&self, id: &str) -> bool {
        self.dir.join("orders").join(format!("{id}.order")).exists()
    }
}
