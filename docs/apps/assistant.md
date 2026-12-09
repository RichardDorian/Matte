# Assistant

TV OS's Assistant is a chat client for an Ollama server you run and choose. It does not include model weights, an account, or a cloud provider.

## Set it up

1. Install and start [Ollama](https://ollama.com/) on a computer reachable by TV OS, then install a model there (for example, `ollama pull qwen3:8b`).
2. In TV OS, open **Settings > Assistant** and enter the server address, such as `http://192.168.1.20:11434`.
3. Select **Check connection**. TV OS lists the model names it finds. Enter the exact name from that list in **Model**.
4. Open **Assistant** from Home, choose **New message**, and type a prompt with the TV OS keyboard.

The configured server must accept Ollama's native API: `GET /api/tags` and `POST /api/chat`. The chat request asks for a complete response (`stream: false`); it may take a while for a model to answer. TV OS supports HTTP on a trusted network and HTTPS when the server has a certificate trusted by TV OS.

## Privacy and network access

The model runs on your server. TV OS sends the configured model name and up to the latest 12 chat messages to that server for each response. Conversations are kept only in memory while the Assistant app is open. The connection check contacts only the configured server. No account or API key is used.

Ollama commonly listens only on its own computer. To connect from another device, make it listen on a network interface and use the computer's reachable address. For the QEMU `NET=user` setup, the host is reachable from the guest at `10.0.2.2`; use `http://10.0.2.2:11434` if Ollama is listening on the host. Only expose an unauthenticated Ollama server to a network you trust.
