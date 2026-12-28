use axum::extract::Request;
use axum::http::{StatusCode, header};

/// Validates that incoming HTTP requests target strictly our loopback listener and do not come
/// from a foreign browser origin.
pub fn check_request(req: &Request, port: u16) -> Result<(), StatusCode> {
    let headers = req.headers();
    let loopback = format!("127.0.0.1:{port}");
    let localhost = format!("localhost:{port}");

    let mut hosts = headers.get_all(header::HOST).iter();
    let host_ok = hosts
        .next()
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == loopback || h == localhost);
    if !host_ok || hosts.next().is_some() {
        return Err(StatusCode::FORBIDDEN);
    }

    let mut origins = headers.get_all(header::ORIGIN).iter();
    if let Some(origin) = origins.next() {
        let allowed_origin = format!("http://{loopback}");
        if origin.as_bytes() != allowed_origin.as_bytes() || origins.next().is_some() {
            return Err(StatusCode::FORBIDDEN);
        }
    }

    Ok(())
}

/// Constant-time byte slice comparison so authentication tokens cannot leak via timing side
/// channels.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
