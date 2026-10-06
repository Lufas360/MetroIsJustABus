fn main() -> std::io::Result<()> {
    service_health::serve("core-api", 8080, None)
}
