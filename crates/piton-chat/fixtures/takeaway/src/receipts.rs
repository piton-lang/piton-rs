/// The queue of the receipt printer. It has no relation to orders that a
/// customer stops.
pub struct Printer {
    jobs: Vec<String>,
}

impl Printer {
    pub fn new() -> Printer {
        Printer { jobs: Vec::new() }
    }

    /// Drops a print job.
    pub fn cancel(&mut self, job: &str) -> bool {
        let before = self.jobs.len();
        self.jobs.retain(|j| j != job);
        before != self.jobs.len()
    }

    pub fn summary(&self) -> String {
        format!("{} receipts waiting", self.jobs.len())
    }
}

impl Default for Printer {
    fn default() -> Printer {
        Printer::new()
    }
}
