//! SDK de plugins del Raid Manager.
//!
//! Genera los bindings del contrato (`wit/raidmgr-plugin.wit`) y añade utilidades. Un plugin:
//!
//! ```ignore
//! use raidmgr_plugin_sdk::prelude::*;
//!
//! struct MiPlugin;
//!
//! impl Guest for MiPlugin {
//!     fn init(_config_json: String) -> Result<(), PluginError> { Ok(()) }
//!     // ...
//! }
//!
//! raidmgr_plugin_sdk::export_plugin!(MiPlugin with_types_in raidmgr_plugin_sdk::bindings);
//! ```
//!
//! Se compila con `cargo build --target wasm32-wasip2 --release`.

/// Bindings generados por `wit-bindgen` a partir del WIT. Los lints de clippy no se aplican a
/// código generado que no controlamos (solo en este módulo).
#[allow(clippy::all, clippy::pedantic)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "../../wit",
        world: "plugin",
        pub_export_macro: true,
        export_macro_name: "export_plugin",
    });
}

pub use bindings::export_plugin;
pub use bindings::exports::raidmgr::plugin::handler::Guest;
pub use bindings::raidmgr::plugin::types::{self, PluginError, WriteOutcome};
pub use bindings::raidmgr::plugin::{
    config, domain_read, domain_write, events, identity, kv, logging, outbound_http, plugin_data,
    plugins, secrets, ui,
};

/// Cabecera de `on-http` con la URL pública del hook del plugin (útil como redirect URI).
pub const HOOK_BASE_HEADER: &str = "x-raidmgr-hook-base";

/// Valor de una cabecera de una petición entrante (sin distinguir mayúsculas).
pub fn header<'a>(request: &'a types::HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

/// Valor de un parámetro de la query de `request.url`, ya decodificado (`%xx` y `+`).
pub fn query_param(request: &types::HttpRequest, name: &str) -> Option<String> {
    let (_, query) = request.url.split_once('?')?;
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| url::decode(k) == name)
        .map(|(_, v)| url::decode(v))
}

/// Ruta de `request.url` sin la query.
pub fn path(request: &types::HttpRequest) -> &str {
    request
        .url
        .split_once('?')
        .map_or(request.url.as_str(), |(p, _)| p)
}

/// Codificación de URLs y formularios (`application/x-www-form-urlencoded`).
pub mod url {
    /// Codifica todo salvo los caracteres no reservados de RFC 3986.
    pub fn encode(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                out.push(char::from(b));
            } else {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(char::from(HEX[usize::from(b >> 4)]));
                out.push(char::from(HEX[usize::from(b & 15)]));
            }
        }
        out
    }

    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }

    /// Decodifica `%xx` y `+` (espacio). Las secuencias rotas se dejan tal cual.
    pub fn decode(s: &str) -> String {
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'+' {
                out.push(b' ');
            } else if b == b'%'
                && let (Some(h), Some(l)) = (
                    bytes.get(i + 1).copied().and_then(hex),
                    bytes.get(i + 2).copied().and_then(hex),
                )
            {
                out.push(h * 16 + l);
                i += 2;
            } else {
                out.push(b);
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// `a=1&b=dos%20palabras`
    pub fn form(pairs: &[(&str, &str)]) -> String {
        pairs
            .iter()
            .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

/// Cabecera `Authorization: Basic …` (RFC 7617).
pub fn basic_auth(user: &str, password: &str) -> String {
    format!("Basic {}", base64(format!("{user}:{password}").as_bytes()))
}

/// Base64 estándar con relleno.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(T[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Redirección `303 See Other` para `on-http` (p. ej. tras `identity::complete_login`).
pub fn redirect(location: &str) -> types::HttpResponse {
    types::HttpResponse {
        status: 303,
        headers: vec![types::HttpHeader {
            name: "location".into(),
            value: location.into(),
        }],
        body: Vec::new(),
    }
}

/// Lo habitual para escribir un plugin.
pub mod prelude {
    pub use super::Guest;
    pub use super::bindings::raidmgr::plugin::types::{
        CoreEvent, EntityKind, HttpHeader, HttpRequest, HttpResponse, PluginError, WriteOutcome,
    };
    pub use super::bindings::raidmgr::plugin::ui::{
        ActionButton, BadgeLevel, ButtonState, Component, KeyValue, Panel, RenderContext, Slot,
    };
    pub use super::{
        basic_auth, config, domain_read, domain_write, events, header, identity, json, kv, log,
        logging, path, plugin_data, query_param, redirect, url,
    };
}

/// Escribe en el log del plugin (visible en su ficha).
pub fn log(level: logging::Level, message: &str) {
    logging::log(level, message);
}

/// Utilidades JSON con errores del contrato.
pub mod json {
    use super::PluginError;

    pub fn parse<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, PluginError> {
        serde_json::from_str(s).map_err(|e| PluginError::Invalid(e.to_string()))
    }

    pub fn to_string<T: serde::Serialize>(v: &T) -> Result<String, PluginError> {
        serde_json::to_string(v).map_err(|e| PluginError::Internal(e.to_string()))
    }
}

/// Respuesta HTTP sencilla para `on-http`.
pub fn http_response(
    status: u16,
    content_type: &str,
    body: impl Into<Vec<u8>>,
) -> types::HttpResponse {
    types::HttpResponse {
        status,
        headers: vec![types::HttpHeader {
            name: "content-type".into(),
            value: content_type.into(),
        }],
        body: body.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_round_trip() {
        let raw = "a b/c?d=é&%";
        assert_eq!(url::encode(raw), "a%20b%2Fc%3Fd%3D%C3%A9%26%25");
        assert_eq!(url::decode(&url::encode(raw)), raw);
        assert_eq!(url::decode("a+b%2"), "a b%2");
        assert_eq!(url::decode("%zz%"), "%zz%");
        assert_eq!(url::form(&[("k", "v 1"), ("x", "&")]), "k=v%201&x=%26");
    }

    #[test]
    fn base64_matches_rfc4648() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
        assert_eq!(
            basic_auth("Aladdin", "open sesame"),
            "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
        );
    }

    #[test]
    fn query_and_path() {
        let r = types::HttpRequest {
            method: "GET".into(),
            url: "/callback?code=a%2Bb&state=xyz".into(),
            headers: vec![],
            body: vec![],
        };
        assert_eq!(path(&r), "/callback");
        assert_eq!(query_param(&r, "code").as_deref(), Some("a+b"));
        assert_eq!(query_param(&r, "state").as_deref(), Some("xyz"));
        assert_eq!(query_param(&r, "nope"), None);
    }
}
