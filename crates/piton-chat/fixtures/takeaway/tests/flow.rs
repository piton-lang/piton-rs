use takeaway::commands::run;

fn call(dir: &str, words: &[&str]) -> Result<String, String> {
    let args: Vec<String> = std::iter::once(dir).chain(words.iter().copied()).map(String::from).collect();
    run(&args)
}

#[test]
fn an_accepted_order_can_stop_for_a_short_time() {
    let dir = std::env::temp_dir().join(format!("takeaway-{}", std::process::id()));
    let dir = dir.to_str().unwrap();
    call(dir, &["place", "a1", "Ida", "soup:2:600"]).unwrap();
    call(dir, &["accept", "a1", "--at", "100"]).unwrap();
    assert!(call(dir, &["cancel", "a1", "--at", "191"]).is_err());
    assert_eq!(call(dir, &["cancel", "a1", "--at", "190"]).unwrap(), "cancelled a1");
    assert_eq!(call(dir, &["refund", "a1"]).unwrap(), "refunded a1 950");
    std::fs::remove_dir_all(dir).unwrap();
}
