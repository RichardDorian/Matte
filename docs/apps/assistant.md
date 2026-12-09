# Assistant

TV OS's Assistant connects to a model server you choose. It does not include model weights or contact a hosted AI service. Configure either Ollama's native API or a server that implements the common OpenAI-compatible chat API.

## Set it up

1. Run a self-hosted model server reachable from TV OS.
2. In **Settings > Assistant**, choose **Ollama** or **OpenAI-compatible**, then enter the server address.
   - Ollama example: `http://192.168.1.20:11434`
   - Compatible API example: `http://192.168.1.20:8000/v1`
3. Optionally enter a bearer API key for the compatible API. TV OS stores it locally in a mode-0600 file, separate from `settings.toml`.
4. Choose **Check connection** to list models, then enter the exact model ID in **Model**.
5. Open **Assistant**, choose **New message**, and type a prompt with the TV OS keyboard.

Ollama uses `GET /api/tags` and `POST /api/chat`. The compatible format uses `GET /v1/models` and `POST /v1/chat/completions`; the server must return model IDs in `data[].id` and chat text in `choices[0].message.content`. Chat requests use `stream: false`. TV OS supports HTTP on a trusted network and HTTPS when the server certificate is trusted.

## Privacy and network access

TV OS sends the configured model name and up to the latest 12 chat messages only to the configured server. Conversations stay in memory while the Assistant app is open. An optional bearer token is sent only to a compatible API server and is not stored in `settings.toml` or written to application logs. Changing the server address clears the saved token.

For QEMU's `NET=user` setup, the host is reachable from the guest at `10.0.2.2`; use the host's listening address and port in Settings.
