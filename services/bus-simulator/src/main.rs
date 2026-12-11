//! Scheduled, durable bus simulator (FR-09/16).
#[tokio::main]
async fn main() -> Result<(), platform::BoxError> {
    bus_simulator::runtime::run().await
}
