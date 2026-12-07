# 10 · Entorno de desarrollo

## Herramientas

```bash
# Rust (estable) y targets
rustup toolchain install stable
rustup target add wasm32-wasip2 aarch64-unknown-linux-gnu
# (rust-toolchain.toml del repo ya pide estos targets y rustfmt/clippy)

# Base de datos
cargo install sqlx-cli --no-default-features --features sqlite,rustls --locked

# Tests, licencias y seguridad
cargo install cargo-nextest --locked
cargo install cargo-deny --locked

# Compilación cruzada para la Raspberry Pi (necesita zig: paquete del sistema o `pip install ziglang`)
cargo install cargo-zigbuild --locked

# Validar el contrato WIT y componentes WASM
cargo install wasm-tools --locked

# Opcionales
cargo install bacon --locked      # recompilar/testear al guardar
cargo install oha --locked        # pruebas de carga HTTP
```

También: `sqlite3` (CLI, para inspeccionar y hacer copias) y `git`.

### Comprobar el contrato

```bash
wasm-tools component wit wit/raidmgr-plugin.wit
```

### Variables para desarrollo

Crea `config.toml` a partir de `config.example.toml` (está en `.gitignore`) y un `.env` local (también ignorado):

```
RAIDMGR_SECRET_KEY=<openssl rand -base64 32>
DATABASE_URL=sqlite://data/dev.db
```

`DATABASE_URL` es la base que usa `sqlx` al compilar (aplica las migraciones con `sqlx migrate run`); el servidor usa la de `config.toml`. Cárgalo con `set -a; source .env; set +a`.

Para entrar en local: pon tu nombre en `security.developers`, arranca y regístrate en `/register`. No hace falta app de Battle.net.

## Claude Code

### Lo que ya viene en el repo

- `CLAUDE.md`: contexto, principios, reglas y comandos.
- `.claude/skills/raidmgr-invariantes`, `raidmgr-contrato-plugins`, `raidmgr-verificar`: se cargan solos al abrir el proyecto.

### Recomendados (de terceros)

Lee el `SKILL.md` de cada uno antes de instalarlo: algunos skills de terceros han tenido avisos de seguridad por instrucciones peligrosas.

| Qué | Para qué | Instalar |
|---|---|---|
| **Superpowers** (obra) | Método: brainstorming → plan → TDD → depuración sistemática → verificar antes de terminar → revisión de código | `/plugin install superpowers@claude-plugins-official` |
| **Trail of Bits skills** | Análisis estático (CodeQL, Semgrep), revisión de diffs de seguridad, verificación de fixes. Importante con plugins de terceros y login | `/plugin marketplace add trailofbits/skills` y luego `/plugin menu` |
| **Rust** (uno solo, para que no se contradigan): `jeffallan/claude-skills` → `rust-engineer` | Rust idiomático, errores, async, clippy | `npx -y skills add jeffallan/claude-skills --skill rust-engineer --agent claude-code` |
| **Axum**: `bobmatnyc/claude-mpm-skills` → `axum` | Routers, extractores, middleware, errores, trazas, tests | `npx skills add bobmatnyc/claude-mpm-skills --skill axum --agent claude-code` |
| **htmx**: `damusix/skills` → `htmx` | htmx 2.x (y notas de la 4 beta) | Ver el README de `damusix/skills` |

Alternativa para Rust: `leonardomso/rust-skills` (265 reglas en 26 categorías, más orientado a revisión). No instales los dos.

### Cómo trabajar

1. Abre Claude Code en la carpeta del repo.
2. Pide un paso del roadmap cada vez: *"Lee CLAUDE.md y docs/08-roadmap.md. Haz el paso 1 de la F1."*
3. Pide primero el plan (modo plan o el `/brainstorm` y `/write-plan` de Superpowers) y apruébalo.
4. Al terminar, el skill `raidmgr-verificar` debe pasar entero. Si algo quedó sin verificar, que lo diga.
5. Commits pequeños, uno por paso o subpaso.

### Lo que Claude Code no debe hacer sin preguntarte

- Cambiar una regla del dominio o relajar una restricción de la base de datos.
- Editar una migración ya aplicada.
- Desactivar lints o tests para que pase el CI.
- Tocar el addon o la app de escritorio (en pausa).
- Añadir dependencias pesadas o servicios externos al core.
