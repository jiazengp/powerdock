use super::*;

#[test]
fn cancelled_expired_or_malformed_transactions_stop_before_opening_a_handle() {
    let metadata = Device {
        path: vec![0],
        node: 0,
        container: None,
        vendor_id: 1,
        product_id: 1,
        product: String::new(),
        usage_page: 0xff00,
        usage: 1,
        input_bytes: 64,
        output_bytes: 64,
        feature_bytes: 0,
    };
    let epoch = AtomicU64::new(2);
    let cancelled = query(
        &metadata,
        0,
        vec![0; 64],
        &epoch,
        1,
        Instant::now() + std::time::Duration::from_secs(1),
        |_| panic!("cancelled query reached parser"),
    );
    assert_eq!(
        cancelled.unwrap_err().code(),
        crate::battery::Failure::Cancelled
    );
    let expired = query(&metadata, 0, vec![0; 64], &epoch, 2, Instant::now(), |_| {
        panic!("expired query reached parser")
    });
    assert_eq!(
        expired.unwrap_err().code(),
        crate::battery::Failure::Timeout
    );
    let malformed = query(
        &metadata,
        0,
        vec![1; 64],
        &epoch,
        2,
        Instant::now() + std::time::Duration::from_secs(1),
        |_| panic!("malformed query reached parser"),
    );
    assert_eq!(
        malformed.unwrap_err().code(),
        crate::battery::Failure::Unsupported
    );
}
