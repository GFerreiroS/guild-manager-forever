//! Plugin mínimo: un panel en la ficha del personaje, un evento (`lineup.published`), una tarea
//! programada, un botón, una función exportada y un login externo de mentira (`identity`).
//! Lo usan los tests de contrato.

use raidmgr_plugin_sdk::logging::Level;
use raidmgr_plugin_sdk::prelude::*;
use raidmgr_plugin_sdk::types::PortraitKind;

struct Hola;

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Counter {
    published: u32,
}

const KEY: &str = "contador";

/// Payload de `lineup.published`.
#[derive(serde::Deserialize)]
struct Published {
    event_id: i64,
}

fn counter() -> Counter {
    kv::get(KEY)
        .ok()
        .flatten()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| json::parse(&s).ok())
        .unwrap_or_default()
}

impl Guest for Hola {
    fn init(config_json: String) -> Result<(), PluginError> {
        let _: serde_json_value::Any = json::parse(&config_json)?;
        log(Level::Info, "hola: init");
        Ok(())
    }

    fn on_event(event: CoreEvent) -> Result<(), PluginError> {
        if event.kind != "lineup.published" {
            return Ok(());
        }
        let mut c = counter();
        c.published += 1;
        kv::set(KEY, json::to_string(&c)?.as_bytes())?;
        let p: Published = json::parse(&event.payload_json)?;
        plugin_data::put(
            EntityKind::Event,
            p.event_id,
            "hola",
            &format!("{{\"seen\":\"{}\"}}", event.uid),
            false,
        )?;
        log(
            Level::Info,
            &format!("convocatoria publicada: {}", p.event_id),
        );
        Ok(())
    }

    fn on_schedule(job: String) -> Result<(), PluginError> {
        log(Level::Debug, &format!("tarea {job}"));
        Ok(())
    }

    fn on_http(request: HttpRequest) -> HttpResponse {
        // Login de ejemplo: un proveedor real haría aquí su OAuth y llamaría a complete-login
        // en el hook de vuelta, con la cuenta ya verificada.
        if request.url.starts_with("/login?") {
            let Some(state) = query_param(&request, "state") else {
                return raidmgr_plugin_sdk::http_response(400, "text/plain", "falta state");
            };
            // Personajes de la cuenta (`chars=1,2,…`, ids del proveedor): el core reclama los
            // de la guild para quien tenga la cuenta vinculada.
            if let Some(chars) = query_param(&request, "chars") {
                let ids: Vec<i64> = chars.split(',').filter_map(|s| s.parse().ok()).collect();
                if let Err(e) = identity::set_account_characters("hola-1", &ids) {
                    log(
                        logging::Level::Warn,
                        &format!("personajes rechazados: {e:?}"),
                    );
                }
            }
            let account = identity::ExternalAccount {
                account_id: "hola-1".into(),
                display_name: Some("Hola#1".into()),
            };
            return match identity::complete_login(&state, &account) {
                Ok(path) => redirect(&path),
                Err(e) => {
                    log(logging::Level::Warn, &format!("login rechazado: {e:?}"));
                    raidmgr_plugin_sdk::http_response(403, "text/plain", "login rechazado")
                }
            };
        }
        let mut r = raidmgr_plugin_sdk::http_response(200, "text/plain", "hola");
        if let Some(base) = header(&request, raidmgr_plugin_sdk::HOOK_BASE_HEADER) {
            r.headers.push(HttpHeader {
                name: "x-hola-base".into(),
                value: base.into(),
            });
        }
        r
    }

    fn render_panel(context: RenderContext) -> Result<Option<Panel>, PluginError> {
        if context.slot != Slot::CharacterPage {
            return Ok(None);
        }
        let ch = domain_read::get_character(context.entity_id)?;
        let greeting = if context.locale == "es" {
            "¡Hola"
        } else {
            "Hello"
        };
        Ok(Some(Panel {
            title: "Hola".into(),
            components: vec![
                Component::Text(format!("{greeting}, {} {}!", ch.name, ch.surname)),
                Component::Pairs(vec![KeyValue {
                    key: "published".into(),
                    value: counter().published.to_string(),
                }]),
                Component::Button(ActionButton {
                    label: "Saludar".into(),
                    action_id: "wave".into(),
                    payload_json: Some(format!("{{\"character_id\":{}}}", ch.id)),
                    confirm: None,
                    state: ButtonState::Ready,
                }),
            ],
        }))
    }

    fn on_action(
        action_id: String,
        payload_json: Option<String>,
        viewer_user_id: Option<i64>,
    ) -> Result<(), PluginError> {
        // Imagen de un pj (payload = su id): un PNG de 1×1, o un SVG que el host debe rechazar.
        if action_id == "portrait" || action_id == "portrait-svg" {
            let id: i64 = payload_json
                .as_deref()
                .and_then(|p| p.trim().parse().ok())
                .ok_or_else(|| PluginError::Invalid("payload".into()))?;
            let image: &[u8] = if action_id == "portrait" {
                TINY_PNG
            } else {
                b"<svg xmlns='http://www.w3.org/2000/svg'/>"
            };
            let _ = domain_write::set_character_portrait(id, PortraitKind::Avatar, image)?;
            return Ok(());
        }
        // Configuración efectiva de un roster (payload = su id), guardada en el kv para el test.
        if action_id == "config" {
            let roster: Option<i64> = payload_json.as_deref().and_then(|p| p.trim().parse().ok());
            let json = config::get(roster)?;
            kv::set("last-config", json.as_bytes())?;
            return Ok(());
        }
        if action_id != "wave" {
            return Err(PluginError::Invalid(action_id));
        }
        events::emit("waved", "{}")?;
        if let Some(user) = viewer_user_id {
            let _ = domain_write::notify_user(user, "waved", "{}", None)?;
        }
        Ok(())
    }

    fn call(function: String, args_json: String) -> Result<String, PluginError> {
        match function.as_str() {
            "greet" => Ok(format!("{{\"hello\":{args_json}}}")),
            _ => Err(PluginError::NotFound),
        }
    }
}

/// PNG válido de 1×1 píxel.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// Objeto JSON cualquiera (para validar la configuración sin depender de `serde_json`).
mod serde_json_value {
    #[derive(serde::Deserialize)]
    pub struct Any {}
}

raidmgr_plugin_sdk::export_plugin!(Hola with_types_in raidmgr_plugin_sdk::bindings);
