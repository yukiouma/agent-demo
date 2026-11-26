# The LLM is served by Ollama through its Anthropic-compatible Messages API

The draft asked for the Anthropic provider in rig, configured from `ANTHROPIC_BASE_URL` in `.env`. That base URL points at `http://localhost:11434`, which is Ollama — not api.anthropic.com. We verified that Ollama 0.40.17 serves a faithful Anthropic-compatible `POST /v1/messages`: the correct response envelope, Anthropic's exact SSE event names, `thinking` blocks, and `tool_use` blocks. We therefore keep the Anthropic provider and point it at the local Ollama endpoint rather than reaching for a hosted Claude account.

## Considered Options

- **Real Anthropic API** — needs a genuine `sk-ant-…` key. The `.env` carries only an `ANTHROPIC_AUTH_TOKEN`, which Ollama ignores outright, so this would have blocked the build on credentials.
- **Ollama's OpenAI-compatible `/v1/chat/completions` instead** — also works, but it contradicts the draft's "Anthropic provider only" instruction and loses the native `thinking` block type the agent-style UI renders.
- **Config-driven, supporting either** — attractive, but the draft's own instruction to read `.env` directly is what makes Ollama work today; supporting a real key later is a config change, not a refactor, because the provider is already the Anthropic one.

## Consequences

Ollama ignores authentication, so the token in `.env` is currently inert. Because rig derives the mandatory `max_tokens` from its own catalog of Claude model ids, and an Ollama model id (`gpt-oss:120b`) is not in that catalog, the wire must be given an explicit default `max_tokens` or every request is rejected locally before it reaches the network. The model id is therefore configuration, not a compiled-in constant.
