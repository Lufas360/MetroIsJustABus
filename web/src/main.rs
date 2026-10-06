fn main() -> std::io::Result<()> {
    service_health::serve("passenger-web", 8082, Some(include_str!("../index.html")))
}
