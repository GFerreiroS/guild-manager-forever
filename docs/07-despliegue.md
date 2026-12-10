# 07 · Despliegue

Objetivo: **un binario + un archivo `.db`**. Referencia de hardware: **Raspberry Pi 4** (2 GB o más; con 1 GB también funciona). Alternativa: cualquier VPS, incluida una VPS ARM (el mismo binario `aarch64`).

## Requisitos

| Qué | Por qué |
|---|---|
| SO de 64 bits (Raspberry Pi OS 64-bit o Ubuntu Server arm64) | El binario es `aarch64` |
| **SSD por USB** (arrancar desde él o, al menos, poner ahí `data/`) | Las escrituras continuas de SQLite desgastan y acaban corrompiendo las tarjetas SD |
| Disipador | La Pi 4 se calienta |
| `git` instalado (`apt install git`) | El marketplace de plugins descarga los catálogos con git (solo cuando lo pide el GM) |
| URL pública con HTTPS | Las cookies seguras, el login de Battle.net (plugin) y las interacciones de Discord lo exigen |

## Compilar (no en la Pi)

Compilar Rust en la Pi es muy lento. Se compila en el PC o en el CI:

```bash
# Con cargo-zigbuild (necesita zig instalado)
cargo zigbuild --release --target aarch64-unknown-linux-gnu -p raidmgr-server

# O con cross (necesita Docker)
cross build --release --target aarch64-unknown-linux-gnu -p raidmgr-server
```

El CI publica los binarios de `x86_64` y `aarch64` en cada versión.

## Estructura en el servidor

```
/opt/raidmgr/
  raidmgr-server         Binario
  config.toml            Configuración (ver config.example.toml)
  plugins/               Plugins instalados
  data/
    raidmgr.db           Base de datos (+ -wal y -shm)
    wasm-cache/          Plugins precompilados
/etc/raidmgr/env         Secretos (permisos 600)
```

## Secretos

En `/etc/raidmgr/env` (nunca en `config.toml` ni en el repositorio):

```
RAIDMGR_SECRET_KEY=<32 bytes en base64>      # cifra los secretos de plugins
```

Genera la clave con `openssl rand -base64 32`. Si se pierde, los secretos de plugins guardados dejan de poder leerse (habrá que volver a introducirlos).

## systemd

`/etc/systemd/system/raidmgr.service`:

```ini
[Unit]
Description=Raid Manager
After=network-online.target
Wants=network-online.target

[Service]
User=raidmgr
Group=raidmgr
WorkingDirectory=/opt/raidmgr
EnvironmentFile=/etc/raidmgr/env
ExecStart=/opt/raidmgr/raidmgr-server --config /opt/raidmgr/config.toml
Restart=on-failure
RestartSec=5
# Endurecimiento
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=/opt/raidmgr/data /opt/raidmgr/plugins

[Install]
WantedBy=multi-user.target
```

```bash
sudo useradd --system --home /opt/raidmgr raidmgr
sudo systemctl daemon-reload
sudo systemctl enable --now raidmgr
journalctl -u raidmgr -f
```

## Exponerlo a internet: Cloudflare Tunnel

Sin abrir puertos en el router y con HTTPS incluido:

1. Instala `cloudflared` en la Pi.
2. `cloudflared tunnel login`, `cloudflared tunnel create raidmgr`.
3. Ruta DNS: `cloudflared tunnel route dns raidmgr raid.tudominio.com`.
4. Configura el túnel hacia `http://127.0.0.1:8080` y actívalo como servicio.
5. En `config.toml`, `public_url = "https://raid.tudominio.com"`.

El servidor escucha solo en `127.0.0.1`. SSE funciona a través del túnel (desactiva el buffering si algún proxy intermedio lo activa).

## Primer arranque

1. Pon tu nombre de usuario en `security.developers` y arranca.
2. Regístrate en `/register` con ese nombre: la cuenta queda activa al momento.
3. Desde Administración → Cuentas nuevas apruebas al resto.

## Plugins: el marketplace

Los plugins se instalan desde la web (D-100): Administración → Plugins → **Marketplace**. El oficial (Battle.net, Resend) ya está puesto; pulsa «Actualizar catálogo» y después «Instalar». Se cargan sin reiniciar, desactivados y sin permisos de escritura: actívalos y concede lo que necesiten en su página. Para un marketplace por `git@…` el usuario del servicio necesita una clave SSH con acceso a ese repositorio.

## Battle.net (plugin `blizzard-forever`, F2)

El core no usa Battle.net. El plugin se instala y lo configura el GM:
1. Instálalo desde Administración → Plugins → Marketplace (oficial → Battle.net → «Instalar»).
2. Crea un cliente en https://develop.battle.net/access/clients con la Redirect URL `https://raid.tudominio.com/plugins/raidmgr/blizzard-forever/hook/callback`.
3. En Administración → Plugins → Battle.net: actívalo y pon los secretos `client_id` y `client_secret` (se cifran con `RAIDMGR_SECRET_KEY`, que tiene que estar definida).
4. Concesiones: lecturas `guild` y `characters`; `write:guild-sync` en **directo** para que la sincronización se aplique sola (solo admite directo o nada, D-85). `write:identity` ya viene en **directo** (D-104): "Entrar con Battle.net" sale en la entrada en cuanto el plugin está activado y con los dos secretos. Pide el scope `openid wow.profile`; al entrar, los pjs de la cuenta que están en la guild se reclaman solos.
5. Comprueba el slug de la guild en Administración → Guild y pulsa "Sincronizar ahora" en Administración → Plugins → Battle.net o en la cabecera de la pestaña Guild (gira hasta que termina; después espera 5 min). El resultado se ve en Administración → Plugins → Battle.net. Después, se sincroniza cada hora.
6. Asigna en Administración → Guild qué rango es GM y cuáles oficiales (al importar, el rango 0 queda como GM y el resto como miembros).

## Correo (plugin `resend`)

Para que «¿Has olvidado la contraseña?» envíe el enlace por correo (D-98):
1. Instala Resend desde el marketplace oficial.
2. En https://resend.com: verifica tu dominio y crea una API key con permiso de envío.
3. En Administración → Plugins → Resend: pon los secretos `api_key` y `from` (p. ej. `Raid Manager <raid@tudominio.com>`), concede `write:email` en **directo** y actívalo.

Sin plugin de correo, un oficial puede crear un enlace para cambiar la contraseña en Administración → Cuentas.

## Copias de seguridad

**Diarias, sin hacer nada (D-99):** el servidor guarda cada día una copia completa en `data/backups/` (las últimas 14; se cambia en `[backup]` de `config.toml`). Mejor si esa carpeta está en otro disco, o cópiala de vez en cuando a otro sitio. Para restaurar: para el servidor, copia `data/backups/raidmgr-AAAA-MM-DD.db` encima de `data/raidmgr.db` y arráncalo.

**Continuas con Litestream** (replica el WAL de SQLite a un almacenamiento S3 compatible o a otra máquina):

```yaml
# /etc/litestream.yml
dbs:
  - path: /opt/raidmgr/data/raidmgr.db
    replicas:
      - url: s3://mi-bucket/raidmgr
```

Además, una copia diaria con un comando (consistente aunque el servidor esté funcionando):

```bash
sqlite3 /opt/raidmgr/data/raidmgr.db ".backup '/ruta/copias/raidmgr-$(date +%F).db'"
```

Prueba a restaurar de vez en cuando. Una copia que no se ha restaurado nunca no es una copia.

## Actualizar

1. Copia el binario nuevo junto al anterior.
2. `systemctl restart raidmgr`. Las migraciones se aplican solas al arrancar (dentro de una transacción).
3. Si algo va mal: vuelve al binario anterior y restaura la copia de antes de actualizar.

## Comprobación

- `GET /health` responde `ok` con la versión.
- Logs en `journalctl -u raidmgr`.
- Objetivos de rendimiento en `04-arquitectura.md`. Prueba de humo tras desplegar: abrir un evento con 40 sign-ups y la convocatoria.
