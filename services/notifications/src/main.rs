fn main() -> std::io::Result<()> {
    service_health::serve("notifications", 8081, None)
}
