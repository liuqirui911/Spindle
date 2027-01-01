# Spindle.Agent

MIT-licensed pure Rust library crate providing AI Agent capabilities and background automation for `Spindle.Launcher`.

Decoupled from the AGPL v3.0 `Spindle.Runtime` via the `AgentHost` trait. Reuses `spindle-bridge-mys` (MIT) for Windows DPAPI encrypted persistence and public Miyoushe helpers.

## Capabilities

- **Multi-provider streaming LLM (`llm/`)**: OpenAI Compatible (OpenAI, DeepSeek, SiliconFlow, OpenRouter, NewAPI), Anthropic Messages, Google Gemini, and local Ollama (`api/chat` + `api/tags`).
- **Tool calling & approval (`tools/`, `runtime/`)**: ReAct loop, cancellation, session persistence, and 3-tier approval (`ReadOnly` / `Mutating` / `Action`).
- **Knowledge retrieval (`tools/knowledge.rs`)**: Local Markdown/TXT search (excluding `research/` and build directories), Miyoushe Genshin post search, and allowlisted OBC wiki summary search.
- **Automation engine (`automation/`)**: Daily Miyoushe sign-in, resin threshold alert with cooldown, post-game-exit gacha sync (Miyoushe -> cache fallback), and scheduled AI brief.

## Verification

```powershell
Set-Location D:\Spindle\src\Spindle.Agent
cargo test
```
