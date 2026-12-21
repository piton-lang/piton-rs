#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Placed,
    Accepted,
    Cancelled,
    Refunded,
}

impl Status {
    pub fn code(self) -> &'static str {
        match self {
            Status::Placed => "P",
            Status::Accepted => "A",
            Status::Cancelled => "X",
            Status::Refunded => "R",
        }
    }

    pub fn parse(code: &str) -> Option<Status> {
        [Status::Placed, Status::Accepted, Status::Cancelled, Status::Refunded].into_iter().find(|s| s.code() == code)
    }
}

#[derive(Debug, Clone)]
pub struct Line {
    pub dish: String,
    pub count: u32,
    pub cents: u32,
}

#[derive(Debug, Clone)]
pub struct Order {
    pub id: String,
    pub customer: String,
    pub status: Status,
    /// The second when the kitchen accepted the order, or 0.
    pub accepted_at: u64,
    pub lines: Vec<Line>,
}

impl Order {
    pub fn total(&self) -> u32 {
        let sum: u32 = self.lines.iter().map(|l| l.count * l.cents).sum();
        // Large orders get ten percent off, rounded down.
        if sum >= 5000 {
            sum - sum / 10
        } else {
            sum
        }
    }
}

pub fn parse_line(text: &str) -> Result<Line, String> {
    let parts: Vec<&str> = text.split(':').collect();
    let [dish, count, cents] = parts[..] else {
        return Err(format!("bad line `{text}`, expected DISH:COUNT:CENTS"));
    };
    let count: u32 = count.parse().map_err(|_| format!("bad count in `{text}`"))?;
    let cents: u32 = cents.parse().map_err(|_| format!("bad price in `{text}`"))?;
    if count == 0 || count > 20 {
        return Err(format!("count of {dish} must be 1 to 20"));
    }
    Ok(Line { dish: dish.to_string(), count, cents })
}
