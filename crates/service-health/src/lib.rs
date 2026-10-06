//! Dependency-free HTTP probe scaffold. Replace with Axum/Tokio before adding domain APIs.
//! This sequential server deliberately implements only GET health probes and a static page.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

pub fn serve(service: &str, default_port: u16, page: Option<&str>) -> io::Result<()> {
    let address =
        std::env::var("BIND_ADDRESS").unwrap_or_else(|_| format!("127.0.0.1:{default_port}"));
    let listener = TcpListener::bind(&address)?;
    eprintln!("service={service} address={address} event=listening");
    for connection in listener.incoming() {
        match connection.and_then(|stream| handle(stream, service, page)) {
            Ok(()) => {}
            Err(error) => eprintln!("service={service} event=request_failed error={error:?}"),
        }
    }
    Ok(())
}

fn handle(mut stream: TcpStream, service: &str, page: Option<&str>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut request = String::new();
    BufReader::new(&stream).take(4096).read_line(&mut request)?;
    let (status, content_type, body) = response(&request, service, page);
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

fn response(
    request: &str,
    service: &str,
    page: Option<&str>,
) -> (&'static str, &'static str, String) {
    match request.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["GET", "/healthz", "HTTP/1.0" | "HTTP/1.1"] => (
            "200 OK",
            "application/json",
            format!("{{\"status\":\"ok\",\"service\":\"{service}\"}}"),
        ),
        ["GET", "/", "HTTP/1.0" | "HTTP/1.1"] if page.is_some() => (
            "200 OK",
            "text/html; charset=utf-8",
            page.unwrap_or_default().to_owned(),
        ),
        ["GET", _, "HTTP/1.0" | "HTTP/1.1"] => ("404 Not Found", "text/plain", "Not found".into()),
        _ => (
            "400 Bad Request",
            "text/plain",
            "Unsupported request".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::response;

    #[test]
    fn health_identifies_the_service() {
        let (status, kind, body) = response("GET /healthz HTTP/1.1\r\n", "core-api", None);
        assert_eq!(status, "200 OK");
        assert_eq!(kind, "application/json");
        assert_eq!(body, r#"{"status":"ok","service":"core-api"}"#);
    }

    #[test]
    fn unknown_routes_and_unsupported_methods_fail() {
        assert_eq!(
            response("GET /tickets HTTP/1.1", "core-api", None).0,
            "404 Not Found"
        );
        assert_eq!(
            response("POST /healthz HTTP/1.1", "core-api", None).0,
            "400 Bad Request"
        );
        assert_eq!(response("", "core-api", None).0, "400 Bad Request");
    }

    #[test]
    fn only_web_serves_the_passenger_page() {
        assert_eq!(
            response("GET / HTTP/1.1", "core-api", None).0,
            "404 Not Found"
        );
        assert_eq!(
            response("GET / HTTP/1.1", "passenger-web", Some("<h1>Metro</h1>")).2,
            "<h1>Metro</h1>"
        );
    }
}
