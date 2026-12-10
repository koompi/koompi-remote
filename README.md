# KOOMPI Remote

Remote desktop for KOOMPI, written in Rust. Connect to any device by its 9-digit
address, with end-to-end encryption, an accept prompt, and optional unattended access.

- **Desktop app**: Tauri v2 + Vite + React + HeroUI v3 (`apps/desktop`)
- **Core**: Rust crates in `crates/` (protocol, networking, capture, input, sessions)
- **Server**: `kr-server` rendezvous + relay (self-hostable)

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design, team contract and dev workflow.

## Quick start

```sh
cargo run -p kr-server                 # local rendezvous + relay on :47800/:47801
cd apps/desktop && pnpm install
pnpm tauri dev                         # desktop app
pnpm dev                               # UI only, in a browser, with a mock backend
```
