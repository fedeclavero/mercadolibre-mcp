# Changelog

## 0.3.3

- Auditoría de catálogo en una llamada MCP o con `catalog-audit`. Filtra por estado, título y stock, informa consultas incompletas y exporta las coincidencias a CSV en la instalación local.
- Paginación de hasta 100 IDs, consultas paralelas limitadas en lotes de 20 y selección de campos para la auditoría.
- Corrección del código de estado de `/items/bulk` para listados, reglas activas y combos.
- Las respuestas JSON no estructuradas del MCP usan formato compacto.

## 0.3.2

- Soporte nativo para **Antigravity** (app de escritorio en `~/.gemini/antigravity/mcp_config.json` y CLI `agy` en `~/.gemini/config/mcp_config.json`) junto con **Claude Code** y **Codex** en Windows 11, macOS y Linux.
- Menú interactivo de `Instalar.cmd` / `onboard` y prueba de humo de Windows 11 ampliados para cubrir los tres clientes.
- Guías para agentes y usuarios (`README.md`, `docs/AGENT_INSTALL.md`, `docs/INSTALACION.md`, `AGENTS.md`, `llms.txt`) reforzadas para usuarios no técnicos (sin abrir terminal), acceso completo desde el momento uno y actualización paso a paso sin rotar credenciales.

## 0.3.1

- Instalador para Windows 11 por usuario. El ejecutable incorpora el runtime de Visual C++ y el ZIP incluye `Instalar.cmd`.
- Instalación y diagnóstico para Claude Code y Codex. Configuración local por stdio.
- El asistente guía al vendedor para conceder todos los permisos funcionales de Mercado Libre y trabajar con acceso completo.

## 0.3.0

- Servidor y CLI en Rust con el SDK oficial de MCP. Conserva 48 herramientas, recursos, recetas, prompts, OAuth y el estado local de 0.2.x.
- El instalador actualiza entradas oficiales que usaban `uvx`, valida el arranque antes de escribir la configuración y conserva comentarios en los archivos JSONC.
- El receptor OAuth abre el puerto antes de iniciar el navegador. La renovación de tokens sigue serializada entre procesos.
- El transporte HTTP aplica la rotación del token al siguiente pedido y admite imágenes por URL HTTPS o base64. En `stdio` también admite archivos locales. Los JPG/PNG deben poder decodificarse.
- El modo solo lectura bloquea cambios en la cuenta, en las reglas del negocio y en el registro local de respuestas.
- La guía del DevCenter indica los permisos funcionales según las operaciones que necesita el vendedor.

## 0.2.0

### Instalación guiada por agentes
- `docs/AGENT_INSTALL.md`: guía única, imperativa y numerada; `AGENTS.md`, `CLAUDE.md`, `llms.txt` y el README apuntan a ella. El agente pide permiso una vez y hace todo el proceso.
- Sin clonar: `uvx --from git+https://github.com/fedeclavero/mercadolibre-mcp mercadolibre-mcp <comando>`.
- Comandos nuevos: `install` (detecta y registra en Claude Code, Claude Desktop, Codex, Gemini CLI, Cursor, Windsurf, VS Code, OpenCode, Antigravity, Cline y Zed; copia de respaldo, mezcla sin pisar, idempotente, verifica), `doctor` (diagnóstico con próximo paso), `devcenter` (valores exactos para crear la app), `mode` (lectura y escritura / solo lectura), `http-token`, `--version`.
- `setup` y `authorize` sin preguntas obligatorias: flags, variables `MELI_*` o stdin; `--json`; `authorize` captura el permiso en `https://localhost` o usa `--start`/`--finish`.
- Transporte HTTP opcional (`serve --transport http`): solo 127.0.0.1, token generado obligatorio, protección de Host/Origin. stdio sigue siendo el predeterminado.
- Modo por defecto de lectura y escritura; solo lectura opcional.

### Que las IAs usen las tools
- Instrucciones del servidor reescritas (usar las tools, no el navegador). Descripciones de todas las tools con "USÁ ESTA TOOL PARA ...".
- Tools nuevas: `meli_start_here`, `meli_find_tool`, `meli_get_recipe`, `meli_status`, `meli_my_items`, `meli_combo_plan` (lectura) y `meli_upload_picture` (sube una imagen verificada desde archivo local, base64 o URL HTTPS). Recetas también como prompts y recursos MCP.
- Los errores terminan con un "Próximo paso"; un 403 nombra el grupo de permisos del DevCenter que falta.

### Compatibilidad
- Mismos nombres y formatos de `config.json`, `token.json` y SQLite; solo se agregan campos opcionales (`mode`). Las tools existentes conservan nombre y parámetros.
