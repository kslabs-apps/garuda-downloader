// Regression tests of dns.rs that carry an issue marker (the suite check reads `*_test.rs`).
use super::*;
use std::time::Instant;

fn addr(last: u8) -> SocketAddr {
    SocketAddr::from(([185, 199, 108, last], 443))
}

// issue: DM-009
#[tokio::test]
async fn an_address_that_never_answers_does_not_hold_up_the_one_that_does() {
    let addrs = vec![addr(1), addr(2), addr(3), addr(4)];
    let started = Instant::now();
    // The first address hangs (as 185.199.108.133 did from the laptop's network); the second answers at once.
    let ordered = reachable_first(addrs.clone(), Duration::from_millis(20), Duration::from_secs(2), |a| async move {
        if a == addr(1) {
            std::future::pending::<bool>().await
        } else {
            a == addr(2)
        }
    })
    .await;
    assert!(started.elapsed() < Duration::from_millis(500), "took {:?}", started.elapsed());
    assert_eq!(ordered, vec![addr(2), addr(1), addr(3), addr(4)]);
}

// issue: DM-009
#[tokio::test]
async fn nothing_answering_or_one_address_leaves_the_order_alone() {
    let addrs = vec![addr(1), addr(2)];
    let none = reachable_first(addrs.clone(), Duration::from_millis(5), Duration::from_millis(100), |_| async { false }).await;
    assert_eq!(none, addrs);
    let hang = reachable_first(addrs.clone(), Duration::from_millis(5), Duration::from_millis(100), |_| std::future::pending::<bool>()).await;
    assert_eq!(hang, addrs);
    let one = reachable_first(vec![addr(9)], Duration::from_millis(5), Duration::from_millis(100), |_| async { false }).await;
    assert_eq!(one, vec![addr(9)]);
}
