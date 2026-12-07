//! Utilidades pequeñas: cookies, escape HTML y redirecciones compatibles con htmx.

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Valor de una cookie.
pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|kv| {
            let (k, v) = kv.trim().split_once('=')?;
            (k == name).then(|| v.to_owned())
        })
}

/// Cabecera `Set-Cookie` segura.
pub fn set_cookie(
    name: &str,
    value: &str,
    max_age_secs: i64,
    secure: bool,
    http_only: bool,
) -> String {
    format!(
        "{name}={value}; Path=/; Max-Age={max_age_secs}; SameSite=Lax{}{}",
        if http_only { "; HttpOnly" } else { "" },
        if secure { "; Secure" } else { "" }
    )
}

/// Escape HTML mínimo (para los pocos sitios fuera de Askama).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Redirección tras una escritura (PRG). Con htmx se usa `HX-Location` para no recargar.
pub fn redirect(headers: &HeaderMap, to: &str) -> Response {
    let to_header = HeaderValue::from_str(to).unwrap_or_else(|_| HeaderValue::from_static("/"));
    if headers.contains_key("HX-Request") {
        let mut r = StatusCode::NO_CONTENT.into_response();
        r.headers_mut().insert("HX-Location", to_header);
        r
    } else {
        let mut r = StatusCode::SEE_OTHER.into_response();
        r.headers_mut().insert(header::LOCATION, to_header);
        r
    }
}

/// Casilla de un formulario HTML (`on` si está marcada).
pub fn checked(v: Option<&String>) -> bool {
    v.is_some_and(|v| matches!(v.as_str(), "on" | "1" | "true" | "yes"))
}

/// Texto vacío → `None`.
pub fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; rm_session=abc; b=2"),
        );
        assert_eq!(cookie(&h, "rm_session").as_deref(), Some("abc"));
        assert_eq!(cookie(&h, "zz"), None);
    }

    #[test]
    fn escapes() {
        assert_eq!(
            escape(r#"<a href="x">'&'</a>"#),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
    }
}
